//! The hardware engine: configuration, discovery, telemetry and monitoring.
//!
//! ```no_run
//! use amo_hardware::HardwareEngine;
//!
//! # fn main() -> amo_hardware::Result<()> {
//! let engine = HardwareEngine::new();
//! let inventory = engine.discover()?;
//! let snapshot = engine.collect()?;
//! # let _ = (inventory, snapshot);
//! # Ok(())
//! # }
//! ```

mod monitor;

pub use monitor::{Monitor, MonitorConfig};

use crate::access::AccessPolicy;
use crate::capabilities::{BackendCapability, Capabilities};
use crate::collectors::network::NetworkProbeConfig;
use crate::collectors::{self, CollectorState, Ctx};
use crate::exec::ExternalTools;
use crate::fs::{FsRoots, ReadOnlyRoot};
use crate::models::cpu::{CpuInventory, CpuTelemetry};
use crate::models::gpu::{GpuDevice, GpuTelemetry};
use crate::models::inventory::{BackendError, Inventory};
use crate::models::memory::{MemoryInventory, MemoryTelemetry};
use crate::models::network::{NetworkInventory, NetworkTelemetry};
use crate::models::power::{PowerInventory, PowerTelemetry};
use crate::models::sensors::{SensorInventory, SensorReading};
use crate::models::storage::{StorageInventory, StorageTelemetry};
use crate::models::system::{InterfaceStatus, SystemInfo, SystemTelemetry};
use crate::models::telemetry::Snapshot;
use crate::plugins::{HardwarePlugin, PluginRegistry, SharedPluginRegistry};
use crate::util::time::Timestamp;
use crate::vendor::pci::PciNames;
use crate::vendor::usb::UsbNames;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

/// Engine configuration.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Filesystem roots (`/proc`, `/sys`, ... or a mock tree).
    pub roots: FsRoots,
    /// Read access policy.
    pub access: AccessPolicy,
    /// Optional external read-only tools.
    pub external_tools: ExternalTools,
    /// Optional TCP latency / loss probe.
    pub network_probe: Option<NetworkProbeConfig>,
    /// How long a discovered inventory is reused before a rescan. `None`
    /// disables expiry (the inventory stays cached until invalidated).
    pub inventory_ttl: Option<Duration>,
}

impl Default for EngineConfig {
    fn default() -> Self {
        EngineConfig {
            roots: FsRoots::system(),
            access: AccessPolicy::normal(),
            external_tools: ExternalTools::disabled(),
            network_probe: None,
            inventory_ttl: Some(Duration::from_secs(30)),
        }
    }
}

/// Builder for [`HardwareEngine`].
pub struct HardwareEngineBuilder {
    config: EngineConfig,
    plugins: Vec<Arc<dyn HardwarePlugin>>,
}

impl HardwareEngineBuilder {
    /// Set the access policy.
    pub fn access_policy(mut self, policy: AccessPolicy) -> Self {
        self.config.access = policy;
        self
    }

    /// Set the filesystem roots (mock trees in tests).
    pub fn roots(mut self, roots: FsRoots) -> Self {
        self.config.roots = roots;
        self
    }

    /// Set the external tools configuration.
    pub fn external_tools(mut self, tools: ExternalTools) -> Self {
        self.config.external_tools = tools;
        self
    }

    /// Set the optional network probe.
    pub fn network_probe(mut self, probe: Option<NetworkProbeConfig>) -> Self {
        self.config.network_probe = probe;
        self
    }

    /// Set the inventory cache lifetime (`None` = no expiry).
    pub fn inventory_ttl(mut self, ttl: Option<Duration>) -> Self {
        self.config.inventory_ttl = ttl;
        self
    }

    /// Register a plugin.
    pub fn plugin(mut self, plugin: Arc<dyn HardwarePlugin>) -> Self {
        self.plugins.push(plugin);
        self
    }

    /// Build the engine.
    pub fn build(self) -> HardwareEngine {
        let mut registry = PluginRegistry::new();
        for p in self.plugins {
            registry.register(p);
        }
        HardwareEngine {
            inner: Arc::new(EngineInner {
                fs: ReadOnlyRoot::with_roots(self.config.roots.clone(), self.config.access),
                tools: self.config.external_tools.clone(),
                state: CollectorState::new(),
                plugins: Arc::new(RwLock::new(registry)),
                cache: Mutex::new(None),
                names: OnceLock::new(),
                config: self.config,
            }),
        }
    }
}

struct Names {
    pci: Option<PciNames>,
    usb: Option<UsbNames>,
}

struct CachedInventory {
    at: Instant,
    inventory: Inventory,
}

struct EngineInner {
    config: EngineConfig,
    fs: ReadOnlyRoot,
    tools: ExternalTools,
    state: CollectorState,
    plugins: SharedPluginRegistry,
    cache: Mutex<Option<CachedInventory>>,
    names: OnceLock<Names>,
}

impl EngineInner {
    fn names(&self) -> &Names {
        self.names.get_or_init(|| Names {
            pci: PciNames::load(&self.fs),
            usb: UsbNames::load(&self.fs),
        })
    }

    fn ctx(&self, timestamp: Timestamp) -> Ctx<'_> {
        let names = self.names();
        Ctx {
            fs: &self.fs,
            tools: &self.tools,
            pci_names: names.pci.as_ref(),
            usb_names: names.usb.as_ref(),
            timestamp,
            state: &self.state,
            probe: self.config.network_probe.as_ref(),
        }
    }

    fn cache_fresh(&self, cached: &CachedInventory) -> bool {
        match self.config.inventory_ttl {
            None => true,
            Some(ttl) => cached.at.elapsed() < ttl,
        }
    }

    fn scan_inventory(&self) -> Inventory {
        let timestamp = Timestamp::now();
        let ctx = self.ctx(timestamp);
        let system = collectors::system::collect_inventory(&ctx);
        let cpu = collectors::cpu::collect_inventory(&ctx);
        let gpu = crate::gpu::discover(&ctx);
        let memory = collectors::memory::collect_inventory(&ctx);
        let storage = collectors::storage::collect_inventory(&ctx);
        let network = collectors::network::collect_inventory(&ctx);
        let motherboard = collectors::motherboard::collect_inventory(&ctx);
        let sensors = collectors::sensors::collect_inventory(&ctx);
        let power = collectors::power::collect_inventory(&ctx);

        let mut capabilities = Capabilities::probe(ctx.fs, ctx.tools);
        capabilities.gpu_vendors = gpu.vendor_capabilities;
        capabilities.backends = backend_capabilities(&capabilities);

        let plugins = self.plugins.read().unwrap_or_else(|p| p.into_inner());
        let (plugin_records, mut errors) = plugins.run_inventory(ctx.fs, timestamp);
        drop(plugins);

        Inventory {
            schema_version: crate::models::inventory::INVENTORY_SCHEMA.to_string(),
            generated_at: timestamp,
            system,
            cpu,
            gpus: gpu.devices,
            memory,
            storage,
            network,
            motherboard,
            sensors,
            power,
            capabilities,
            plugins: plugin_records,
            errors: {
                errors.sort_by(|a, b| a.backend.cmp(&b.backend));
                errors
            },
        }
    }

    fn inventory(&self) -> Inventory {
        {
            let cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(cached) = cache.as_ref() {
                if self.cache_fresh(cached) {
                    return cached.inventory.clone();
                }
            }
        }
        let inventory = self.scan_inventory();
        let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        *cache = Some(CachedInventory {
            at: Instant::now(),
            inventory: inventory.clone(),
        });
        inventory
    }

    fn gpu_devices(&self) -> Vec<GpuDevice> {
        self.inventory().gpus
    }

    fn collect_snapshot(&self) -> Snapshot {
        let timestamp = Timestamp::now();
        let ctx = self.ctx(timestamp);
        let gpu_devices = self.gpu_devices();
        let system = collectors::system::collect_telemetry(&ctx);
        let cpu = collectors::cpu::collect_telemetry(&ctx);
        let gpus = crate::gpu::collect_telemetry(&ctx, &gpu_devices);
        let memory = collectors::memory::collect_telemetry(&ctx);
        let storage = collectors::storage::collect_telemetry(&ctx);
        let network = collectors::network::collect_telemetry(&ctx);
        let sensors = collectors::sensors::collect_telemetry(&ctx);
        let power = collectors::power::collect_telemetry(&ctx);
        let plugins = self.plugins.read().unwrap_or_else(|p| p.into_inner());
        let (plugin_records, mut errors) = plugins.run_telemetry(ctx.fs, timestamp);
        drop(plugins);
        errors.sort_by(|a, b| a.backend.cmp(&b.backend));
        Snapshot {
            schema_version: crate::models::telemetry::SNAPSHOT_SCHEMA.to_string(),
            captured_at: timestamp,
            system,
            cpu,
            gpus,
            memory,
            storage,
            network,
            sensors,
            power,
            plugins: plugin_records,
            errors,
        }
    }
}

fn backend_capabilities(caps: &Capabilities) -> Vec<BackendCapability> {
    let status = |name: &str| caps.interface(name);
    let entry =
        |id: &str, category: &str, status: InterfaceStatus, privileged: bool, description: &str| {
            BackendCapability {
                id: id.to_string(),
                category: category.to_string(),
                status,
                privileged,
                description: description.to_string(),
            }
        };
    vec![
        entry(
            "cpu.proc",
            "cpu",
            status("proc.cpuinfo"),
            false,
            "/proc/cpuinfo, /proc/stat",
        ),
        entry(
            "cpu.sysfs",
            "cpu",
            status("sys.cpu"),
            false,
            "cpufreq, topology, caches",
        ),
        entry(
            "memory.proc",
            "memory",
            status("proc.meminfo"),
            false,
            "/proc/meminfo",
        ),
        entry(
            "memory.smbios",
            "memory",
            status("sys.dmi.tables"),
            true,
            "DIMM information from SMBIOS",
        ),
        entry(
            "storage.sysfs",
            "storage",
            status("sys.block"),
            false,
            "block devices and I/O stats",
        ),
        entry(
            "storage.smart-nvme",
            "storage",
            status("dev.nvme0"),
            true,
            "NVMe SMART log page",
        ),
        entry(
            "network.sysfs",
            "network",
            status("sys.net"),
            false,
            "interfaces and counters",
        ),
        entry(
            "network.proc",
            "network",
            status("proc.net.dev"),
            false,
            "/proc/net/dev fallback",
        ),
        entry(
            "sensors.hwmon",
            "sensors",
            status("sys.hwmon"),
            false,
            "hwmon chips",
        ),
        entry(
            "sensors.thermal",
            "sensors",
            status("sys.thermal"),
            false,
            "thermal zones",
        ),
        entry(
            "power.supply",
            "power",
            status("sys.power_supply"),
            false,
            "batteries and AC",
        ),
        entry(
            "power.powercap",
            "power",
            status("sys.powercap"),
            false,
            "RAPL energy counters",
        ),
        entry(
            "motherboard.dmi",
            "motherboard",
            status("sys.dmi.id"),
            false,
            "DMI strings",
        ),
        entry(
            "motherboard.smbios",
            "motherboard",
            status("sys.dmi.tables"),
            true,
            "raw SMBIOS table",
        ),
        entry(
            "motherboard.pci",
            "motherboard",
            status("sys.pci"),
            false,
            "PCI topology",
        ),
        entry(
            "motherboard.usb",
            "motherboard",
            status("sys.usb"),
            false,
            "USB topology",
        ),
        entry(
            "motherboard.drm",
            "motherboard",
            status("sys.drm"),
            false,
            "display connectors / EDID",
        ),
        entry(
            "system.proc",
            "system",
            status("proc.uptime"),
            false,
            "OS, kernel, uptime",
        ),
    ]
}

/// The hardware detection engine.
#[derive(Clone)]
pub struct HardwareEngine {
    inner: Arc<EngineInner>,
}

impl Default for HardwareEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl HardwareEngine {
    /// Create an engine with default configuration (normal user mode, no
    /// external tools, real system paths).
    pub fn new() -> Self {
        HardwareEngineBuilder {
            config: EngineConfig::default(),
            plugins: Vec::new(),
        }
        .build()
    }

    /// Start configuring an engine.
    pub fn builder() -> HardwareEngineBuilder {
        HardwareEngineBuilder {
            config: EngineConfig::default(),
            plugins: Vec::new(),
        }
    }

    /// Effective configuration.
    pub fn config(&self) -> &EngineConfig {
        &self.inner.config
    }

    /// Read-only filesystem view used by the engine.
    pub fn fs(&self) -> &ReadOnlyRoot {
        &self.inner.fs
    }

    /// Discover the static hardware inventory.
    pub fn discover(&self) -> crate::Result<Inventory> {
        Ok(self.inner.inventory())
    }

    /// Force a rescan, discarding the cached inventory.
    pub fn refresh(&self) -> crate::Result<Inventory> {
        self.invalidate_cache();
        self.discover()
    }

    /// Drop the cached inventory.
    pub fn invalidate_cache(&self) {
        let mut cache = self.inner.cache.lock().unwrap_or_else(|p| p.into_inner());
        *cache = None;
    }

    /// Collect a live telemetry snapshot.
    pub fn collect(&self) -> crate::Result<Snapshot> {
        Ok(self.inner.collect_snapshot())
    }

    /// Report available interfaces and backends.
    pub fn capabilities(&self) -> Capabilities {
        let cached = {
            let cache = self.inner.cache.lock().unwrap_or_else(|p| p.into_inner());
            cache.as_ref().map(|c| c.inventory.capabilities.clone())
        };
        if let Some(caps) = cached {
            return caps;
        }
        let timestamp = Timestamp::now();
        let ctx = self.inner.ctx(timestamp);
        Capabilities::probe(ctx.fs, ctx.tools)
    }

    /// Discover sensors only.
    pub fn sensors(&self) -> SensorInventory {
        let timestamp = Timestamp::now();
        let ctx = self.inner.ctx(timestamp);
        collectors::sensors::collect_inventory(&ctx)
    }

    /// Read live sensor values only.
    pub fn sensor_readings(&self) -> Vec<SensorReading> {
        let timestamp = Timestamp::now();
        let ctx = self.inner.ctx(timestamp);
        collectors::sensors::collect_telemetry(&ctx)
    }

    /// Collect CPU telemetry only (independent collector scheduling).
    pub fn collect_cpu(&self) -> CpuTelemetry {
        let timestamp = Timestamp::now();
        let ctx = self.inner.ctx(timestamp);
        collectors::cpu::collect_telemetry(&ctx)
    }

    /// Collect memory telemetry only.
    pub fn collect_memory(&self) -> MemoryTelemetry {
        let timestamp = Timestamp::now();
        let ctx = self.inner.ctx(timestamp);
        collectors::memory::collect_telemetry(&ctx)
    }

    /// Collect storage telemetry only.
    pub fn collect_storage(&self) -> Vec<StorageTelemetry> {
        let timestamp = Timestamp::now();
        let ctx = self.inner.ctx(timestamp);
        collectors::storage::collect_telemetry(&ctx)
    }

    /// Collect network telemetry only.
    pub fn collect_network(&self) -> Vec<NetworkTelemetry> {
        let timestamp = Timestamp::now();
        let ctx = self.inner.ctx(timestamp);
        collectors::network::collect_telemetry(&ctx)
    }

    /// Collect power telemetry only.
    pub fn collect_power(&self) -> PowerTelemetry {
        let timestamp = Timestamp::now();
        let ctx = self.inner.ctx(timestamp);
        collectors::power::collect_telemetry(&ctx)
    }

    /// Collect GPU telemetry only.
    pub fn collect_gpus(&self) -> Vec<GpuTelemetry> {
        let timestamp = Timestamp::now();
        let ctx = self.inner.ctx(timestamp);
        let devices = self.inner.gpu_devices();
        crate::gpu::collect_telemetry(&ctx, &devices)
    }

    /// Register a plugin at runtime.
    pub fn register_plugin(&self, plugin: Arc<dyn HardwarePlugin>) {
        let mut registry = self
            .inner
            .plugins
            .write()
            .unwrap_or_else(|p| p.into_inner());
        registry.register(plugin);
        drop(registry);
        self.invalidate_cache();
    }

    /// Names of registered plugins.
    pub fn plugin_names(&self) -> Vec<String> {
        let registry = self.inner.plugins.read().unwrap_or_else(|p| p.into_inner());
        registry.names()
    }

    /// Serialize the inventory to JSON.
    pub fn inventory_json(&self) -> crate::Result<String> {
        crate::serialization::to_json(&self.discover()?)
    }

    /// Serialize a snapshot to JSON.
    pub fn snapshot_json(&self) -> crate::Result<String> {
        crate::serialization::to_json(&self.collect()?)
    }

    /// Serialize capabilities to JSON.
    pub fn capabilities_json(&self) -> crate::Result<String> {
        crate::serialization::to_json(&self.capabilities())
    }

    /// Start continuous monitoring with a fixed interval.
    pub fn monitor(&self, interval: Duration) -> Monitor {
        self.monitor_with(MonitorConfig::new(interval))
    }

    /// Start continuous monitoring with an explicit configuration.
    pub fn monitor_with(&self, config: MonitorConfig) -> Monitor {
        monitor::spawn(self.clone(), config)
    }
}

/// Re-exported for downstream users building custom collectors.
pub use collectors::CollectorState as SharedCollectorState;

/// Helper type aliases for the category documents.
pub type CpuDocument = CpuInventory;
/// Memory document alias.
pub type MemoryDocument = MemoryInventory;
/// Storage document alias.
pub type StorageDocument = StorageInventory;
/// Network document alias.
pub type NetworkDocument = NetworkInventory;
/// Power document alias.
pub type PowerDocument = PowerInventory;
/// System document alias.
pub type SystemDocument = SystemInfo;
/// System telemetry alias.
pub type SystemTelemetryDocument = SystemTelemetry;
/// Backend error alias.
pub type EngineBackendError = BackendError;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_engine_constructs() {
        let engine = HardwareEngine::new();
        assert_eq!(engine.config().roots, FsRoots::system());
        assert!(!engine.config().access.allow_elevated_readonly);
        assert!(engine.plugin_names().is_empty());
    }

    #[test]
    fn discovers_real_system() {
        let engine = HardwareEngine::new();
        let inventory = engine.discover().unwrap();
        assert_eq!(
            inventory.schema_version,
            crate::models::inventory::INVENTORY_SCHEMA
        );
        assert!(!inventory.system.architecture.is_empty());
        // CPU info is readable in any sane Linux environment.
        assert!(inventory.cpu.logical_threads.unwrap_or(0) >= 1);
        // And a snapshot can be collected right away.
        let snapshot = engine.collect().unwrap();
        assert_eq!(
            snapshot.schema_version,
            crate::models::telemetry::SNAPSHOT_SCHEMA
        );
    }
}
