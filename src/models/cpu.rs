//! CPU inventory and telemetry models.

use crate::models::metric::{Metric, Unit};
use serde::{Deserialize, Serialize};

/// One cache level reported by the kernel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuCache {
    /// Cache level (1 = L1, ...).
    pub level: u32,
    /// `data`, `instruction` or `unified`.
    pub kind: String,
    /// Size.
    pub size: Metric<u64>,
    /// CPUs sharing this cache.
    pub shared_cpus: Vec<u32>,
    /// Associativity, when exposed.
    pub ways: Option<u32>,
    /// Cache line size in bytes.
    pub line_size: Option<u32>,
    /// Number of sets.
    pub sets: Option<u32>,
}

/// Static information about one logical CPU.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuCore {
    /// Logical CPU id.
    pub id: u32,
    /// Core id inside the package.
    pub core_id: Option<u32>,
    /// Physical package (socket) id.
    pub package_id: Option<u32>,
    /// Die id.
    pub die_id: Option<u32>,
    /// Cluster id (ARM big.LITTLE).
    pub cluster_id: Option<u32>,
    /// Sibling threads sharing the core.
    pub thread_siblings: Vec<u32>,
    /// NUMA node.
    pub numa_node: Option<u32>,
    /// Minimum frequency.
    pub min_freq: Metric<u64>,
    /// Maximum frequency.
    pub max_freq: Metric<u64>,
}

/// NUMA node information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NumaNode {
    /// Node id.
    pub id: u32,
    /// CPUs attached to the node.
    pub cpus: Vec<u32>,
    /// Total memory.
    pub memory_total: Metric<u64>,
    /// Free memory.
    pub memory_free: Metric<u64>,
    /// Distance vector to other nodes.
    pub distance: Vec<u32>,
}

/// Static CPU inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuInventory {
    /// Vendor name (`Intel`, `AMD`, `ARM`, `Qualcomm`, ...).
    pub vendor: Option<String>,
    /// Raw vendor id string from cpuinfo.
    pub vendor_id: Option<String>,
    /// Marketing model name.
    pub model: Option<String>,
    /// Architecture (`x86_64`, `aarch64`).
    pub architecture: String,
    /// ARM implementer id.
    pub implementer: Option<u32>,
    /// ARM part id.
    pub part: Option<u32>,
    /// x86 family.
    pub family: Option<u32>,
    /// x86 model.
    pub model_number: Option<u32>,
    /// x86 stepping.
    pub stepping: Option<u32>,
    /// Physical cores.
    pub physical_cores: Option<u32>,
    /// Logical threads.
    pub logical_threads: Option<u32>,
    /// Sockets/packages.
    pub sockets: Option<u32>,
    /// Microcode revision.
    pub microcode: Option<String>,
    /// Minimum frequency across CPUs.
    pub min_freq: Metric<u64>,
    /// Maximum frequency across CPUs.
    pub max_freq: Metric<u64>,
    /// Base frequency when reported (e.g. `cpu MHz` on x86).
    pub base_freq: Metric<u64>,
    /// ISA feature flags.
    pub flags: Vec<String>,
    /// Cache hierarchy.
    pub caches: Vec<CpuCache>,
    /// Per-logical-CPU topology.
    pub cores: Vec<CpuCore>,
    /// NUMA nodes.
    pub numa_nodes: Vec<NumaNode>,
    /// BogoMIPS (informational only, not a frequency).
    pub bogomips: Option<f64>,
    /// ARM `Hardware` string.
    pub hardware: Option<String>,
    /// ARM `Revision` string.
    pub revision: Option<String>,
    /// Scaling driver (`intel_pstate`, `acpi-cpufreq`, `cpufreq-dt`, ...).
    pub scaling_driver: Option<String>,
    /// Available governors.
    pub governors: Vec<String>,
}

/// Live per-core telemetry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoreTelemetry {
    /// Logical CPU id.
    pub id: u32,
    /// Utilization since the previous sample.
    pub usage: Metric<f64>,
    /// Current frequency.
    pub frequency: Metric<u64>,
    /// Minimum frequency.
    pub min_freq: Metric<u64>,
    /// Maximum frequency.
    pub max_freq: Metric<u64>,
    /// Temperature, when a per-core sensor exists.
    pub temperature: Metric<f64>,
    /// Scaling governor.
    pub governor: Option<String>,
}

/// Throttling / performance-state information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThrottlingInfo {
    /// Thermal throttle event count (since boot).
    pub thermal_events: Metric<u64>,
    /// Power limit throttle event count.
    pub power_events: Metric<u64>,
    /// Core throttle event count.
    pub core_events: Metric<u64>,
    /// Turbo enabled.
    pub turbo: Metric<bool>,
    /// Currently throttled (derived from counter deltas between samples).
    pub throttled: Metric<bool>,
    /// Scaling driver.
    pub scaling_driver: Option<String>,
    /// Governor.
    pub governor: Option<String>,
    /// `energy_performance_preference`, when present.
    pub energy_performance_preference: Option<String>,
}

/// Live CPU telemetry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuTelemetry {
    /// Aggregate utilization.
    pub usage: Metric<f64>,
    /// Per-logical-CPU telemetry.
    pub cores: Vec<CoreTelemetry>,
    /// Package temperature.
    pub package_temperature: Metric<f64>,
    /// Package power.
    pub package_power: Metric<f64>,
    /// Power limit 1 (long term).
    pub pl1: Metric<f64>,
    /// Power limit 2 (short term).
    pub pl2: Metric<f64>,
    /// CPU voltage.
    pub voltage: Metric<f64>,
    /// Throttling state.
    pub throttling: ThrottlingInfo,
    /// Context switches (counter).
    pub context_switches: Metric<u64>,
    /// Processes currently running.
    pub processes_running: Metric<u64>,
    /// Processes blocked on I/O.
    pub processes_blocked: Metric<u64>,
}

/// Convert kHz to MHz.
pub fn khz_to_mhz(khz: u64) -> u64 {
    khz / 1000
}

/// Unit used by CPU frequency metrics.
pub const CPU_FREQ_UNIT: Unit = Unit::Megahertz;
