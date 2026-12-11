//! Native Linux collectors.
//!
//! Each collector is independent: it reads only through [`ReadOnlyRoot`],
//! records per-metric availability instead of failing the whole scan, and keeps
//! its own sampling state for rate calculations.

pub mod cpu;
pub mod memory;
pub mod motherboard;
pub mod network;
pub mod power;
pub mod sensors;
pub mod storage;
pub mod system;

use crate::exec::ExternalTools;
use crate::fs::ReadOnlyRoot;
use crate::models::inventory::BackendError;
use crate::models::metric::{Availability, Metric, Source, Unit};
use crate::util::parsers::{parse_f64, parse_u64};
use crate::util::time::Timestamp;
use crate::vendor::pci::PciNames;
use crate::vendor::usb::UsbNames;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

/// Read a numeric sysfs metric, preserving permission / availability details.
pub fn read_metric_u64(fs: &ReadOnlyRoot, path: &Path, unit: Unit, source: Source) -> Metric<u64> {
    match fs.read_string(path) {
        Ok(text) => match parse_u64(&text) {
            Some(v) => Metric::supported(v, unit, source),
            None => Metric::error("unparsable numeric value", unit, source),
        },
        Err(e) => Metric::from_io_error(&e, unit, source),
    }
}

/// Read a floating point sysfs metric.
pub fn read_metric_f64(fs: &ReadOnlyRoot, path: &Path, unit: Unit, source: Source) -> Metric<f64> {
    match fs.read_string(path) {
        Ok(text) => match parse_f64(&text) {
            Some(v) => Metric::supported(v, unit, source),
            None => Metric::error("unparsable numeric value", unit, source),
        },
        Err(e) => Metric::from_io_error(&e, unit, source),
    }
}

/// Read a string metric (trimmed).
pub fn read_metric_string(fs: &ReadOnlyRoot, path: &Path, source: Source) -> Metric<String> {
    match fs.read_string(path) {
        Ok(text) => Metric::supported(text.trim().to_string(), Unit::State, source),
        Err(e) => Metric::from_io_error(&e, Unit::State, source),
    }
}

/// Metric from an optional value: `Some` is supported, `None` unsupported.
pub fn opt_metric<T>(value: Option<T>, unit: Unit, source: Source) -> Metric<T> {
    match value {
        Some(v) => Metric::supported(v, unit, source),
        None => Metric::unsupported(unit, source),
    }
}

/// Shared context handed to every collector.
pub struct Ctx<'a> {
    /// Read-only kernel interface access.
    pub fs: &'a ReadOnlyRoot,
    /// Allow-listed external tools (possibly disabled).
    pub tools: &'a ExternalTools,
    /// Parsed `pci.ids`, when available.
    pub pci_names: Option<&'a PciNames>,
    /// Parsed `usb.ids`, when available.
    pub usb_names: Option<&'a UsbNames>,
    /// Timestamp of this collection.
    pub timestamp: Timestamp,
    /// Sampling state shared between collection rounds.
    pub state: &'a CollectorState,
    /// Optional TCP latency / loss probe configuration.
    pub probe: Option<&'a crate::collectors::network::NetworkProbeConfig>,
}

impl<'a> Ctx<'a> {
    /// Record a non-fatal backend error.
    pub fn error(
        &self,
        errors: &mut Vec<BackendError>,
        backend: &str,
        category: &str,
        message: impl Into<String>,
    ) {
        errors.push(BackendError::new(
            backend,
            category,
            message,
            Availability::Error,
        ));
    }

    /// Optional network probe configuration.
    pub fn probe(&self) -> Option<&crate::collectors::network::NetworkProbeConfig> {
        self.probe
    }
}

/// Per-collector sampling state used to derive rates and utilization.
#[derive(Default)]
pub struct CollectorState {
    cpu_times: Mutex<Option<Vec<CpuTime>>>,
    storage_io: Mutex<HashMap<String, IoCounters>>,
    network: Mutex<HashMap<String, NetCounters>>,
    energy: Mutex<HashMap<String, EnergySample>>,
    throttle: Mutex<Option<ThrottleCounters>>,
}

impl CollectorState {
    /// Fresh state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Previous CPU time sample.
    pub fn cpu_times(&self) -> Option<Vec<CpuTime>> {
        lock(&self.cpu_times).clone()
    }

    /// Store a CPU time sample.
    pub fn set_cpu_times(&self, sample: Vec<CpuTime>) {
        *lock(&self.cpu_times) = Some(sample);
    }

    /// Previous I/O counters for a block device.
    pub fn storage_io(&self, name: &str) -> Option<IoCounters> {
        lock(&self.storage_io).get(name).copied()
    }

    /// Store I/O counters for a block device.
    pub fn set_storage_io(&self, name: &str, counters: IoCounters) {
        lock(&self.storage_io).insert(name.to_string(), counters);
    }

    /// Previous network counters for an interface.
    pub fn network(&self, name: &str) -> Option<NetCounters> {
        lock(&self.network).get(name).copied()
    }

    /// Store network counters for an interface.
    pub fn set_network(&self, name: &str, counters: NetCounters) {
        lock(&self.network).insert(name.to_string(), counters);
    }

    /// Previous energy sample for a powercap domain.
    pub fn energy(&self, name: &str) -> Option<EnergySample> {
        lock(&self.energy).get(name).copied()
    }

    /// Store an energy sample.
    pub fn set_energy(&self, name: &str, sample: EnergySample) {
        lock(&self.energy).insert(name.to_string(), sample);
    }

    /// Previous throttling counters.
    pub fn throttle(&self) -> Option<ThrottleCounters> {
        *lock(&self.throttle)
    }

    /// Store throttling counters.
    pub fn set_throttle(&self, counters: ThrottleCounters) {
        *lock(&self.throttle) = Some(counters);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One CPU's time counters from `/proc/stat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuTime {
    /// Logical CPU id (`None` = aggregate).
    pub id: Option<u32>,
    /// Idle time (idle + iowait), in USER_HZ ticks.
    pub idle: u64,
    /// Total time, in USER_HZ ticks.
    pub total: u64,
}

/// Block device I/O counters snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoCounters {
    /// Read requests completed.
    pub read_ios: u64,
    /// Read sectors (512 bytes).
    pub read_sectors: u64,
    /// Read time in ms.
    pub read_ticks: u64,
    /// Write requests completed.
    pub write_ios: u64,
    /// Write sectors.
    pub write_sectors: u64,
    /// Write time in ms.
    pub write_ticks: u64,
    /// Time the device was busy, in ms.
    pub io_ticks: u64,
    /// Wall-clock instant of the sample.
    pub at: Instant,
}

/// Network interface counters snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetCounters {
    /// Received bytes.
    pub rx_bytes: u64,
    /// Transmitted bytes.
    pub tx_bytes: u64,
    /// Received packets.
    pub rx_packets: u64,
    /// Transmitted packets.
    pub tx_packets: u64,
    /// Wall-clock instant of the sample.
    pub at: Instant,
}

/// Energy counter snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnergySample {
    /// Energy in microjoules.
    pub energy_uj: u64,
    /// Wall-clock instant.
    pub at: Instant,
}

/// Throttle counters snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThrottleCounters {
    /// Thermal events.
    pub thermal: u64,
    /// Power events.
    pub power: u64,
    /// Core events.
    pub core: u64,
}

/// Compute a counter rate per second, guarding against counter resets and a
/// zero time delta.
pub fn counter_rate(prev: u64, now: u64, elapsed_secs: f64) -> Option<f64> {
    if elapsed_secs <= 0.0 || now < prev {
        return None;
    }
    Some((now - prev) as f64 / elapsed_secs)
}

/// Compute utilization percentage from two (busy, total) samples.
pub fn utilization(prev_busy_total: (u64, u64), now_busy_total: (u64, u64)) -> Option<f64> {
    let (prev_busy, prev_total) = prev_busy_total;
    let (busy, total) = now_busy_total;
    if total <= prev_total || busy < prev_busy {
        return None;
    }
    let d_total = (total - prev_total) as f64;
    let d_busy = (busy - prev_busy) as f64;
    if d_total <= 0.0 {
        return None;
    }
    Some((d_busy / d_total * 100.0).clamp(0.0, 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_guard_against_resets() {
        assert_eq!(counter_rate(100, 300, 2.0), Some(100.0));
        assert_eq!(counter_rate(300, 100, 2.0), None);
        assert_eq!(counter_rate(100, 200, 0.0), None);
    }

    #[test]
    fn utilization_is_a_percentage() {
        let u = utilization((100, 200), (150, 300)).unwrap();
        assert!((u - 50.0).abs() < 1e-9);
        assert_eq!(utilization((100, 200), (100, 200)), None);
    }
}
