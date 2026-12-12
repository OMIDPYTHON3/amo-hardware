//! Public engine API: builder, inventory caching, plugins, per-category
//! collectors and native documents.

mod common;

use amo_hardware::access::AccessPolicy;
use amo_hardware::engine::HardwareEngine;
use amo_hardware::models::metric::{Metric, Source, Unit};
use amo_hardware::models::plugin::{PluginMetric, PluginRecord};
use amo_hardware::plugins::{HardwarePlugin, PluginContext, PluginError};
use common::{proc_meminfo, proc_stat, Fixture};
use std::sync::Arc;
use std::time::Duration;

fn base_fixture() -> Fixture {
    let f = Fixture::new();
    f.file("etc/os-release", "ID=test\nNAME=\"Test\"\n");
    f.file(
        "proc/cpuinfo",
        "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Test CPU\n",
    );
    f.file("proc/stat", proc_stat(1));
    f.file("proc/meminfo", proc_meminfo(1024));
    f.file("proc/mounts", "/dev/sda1 / ext4 rw 0 0\n");
    f.file("proc/uptime", "10 9\n");
    f.file("sys/class/hwmon/hwmon0/name", "coretemp");
    f.file("sys/class/hwmon/hwmon0/temp1_input", "40000");
    f.file("sys/class/net/eth0/statistics/rx_bytes", "100");
    f.file("sys/class/net/eth0/statistics/tx_bytes", "50");
    f.file("sys/class/net/eth0/statistics/rx_packets", "10");
    f.file("sys/class/net/eth0/statistics/tx_packets", "5");
    f.file("sys/block/sda/size", "1024");
    f.file("sys/block/sda/stat", "1 0 8 1 1 0 8 1 0 1 1\n");
    f
}

fn record(name: &str) -> PluginRecord {
    PluginRecord {
        plugin: "demo".into(),
        version: "1.0.0".into(),
        category: "sensor".into(),
        name: name.into(),
        attributes: Default::default(),
        metrics: vec![PluginMetric {
            name: "value".into(),
            metric: Metric::supported(21.0, Unit::Percent, Source::plugin("demo", "value")),
        }],
    }
}

struct DemoPlugin;

impl HardwarePlugin for DemoPlugin {
    fn name(&self) -> &str {
        "demo"
    }

    fn version(&self) -> &str {
        "1.0.0"
    }

    fn inventory(&self, _ctx: &PluginContext<'_>) -> Result<Vec<PluginRecord>, PluginError> {
        Ok(vec![record("demo-inventory")])
    }

    fn telemetry(&self, _ctx: &PluginContext<'_>) -> Result<Vec<PluginRecord>, PluginError> {
        Ok(vec![record("demo-telemetry")])
    }
}

struct OtherPlugin;

impl HardwarePlugin for OtherPlugin {
    fn name(&self) -> &str {
        "other"
    }
}

#[test]
fn builder_configures_the_engine() {
    let f = base_fixture();
    let engine = HardwareEngine::builder()
        .roots(amo_hardware::fs::FsRoots::under(f.base()))
        .access_policy(AccessPolicy::elevated_read_only())
        .inventory_ttl(None)
        .build();
    assert!(engine.config().access.allow_elevated_readonly);
    assert_eq!(engine.config().inventory_ttl, None);
    assert!(!engine.config().external_tools.is_enabled());
    assert!(engine.fs().roots().proc.ends_with("proc"));
}

#[test]
fn inventory_is_cached_until_invalidated() {
    let f = base_fixture();
    let engine = f.engine_ttl(Duration::from_secs(60));
    assert_eq!(engine.discover().unwrap().sensors.hwmon.len(), 1);
    f.file("sys/class/hwmon/hwmon1/name", "nvme");
    f.file("sys/class/hwmon/hwmon1/temp1_input", "30000");
    // Cached: the new chip is not visible yet.
    assert_eq!(engine.discover().unwrap().sensors.hwmon.len(), 1);
    engine.invalidate_cache();
    assert_eq!(engine.discover().unwrap().sensors.hwmon.len(), 2);
}

#[test]
fn inventory_cache_expires_after_ttl() {
    let f = base_fixture();
    let engine = f.engine_ttl(Duration::from_millis(10));
    assert_eq!(engine.discover().unwrap().sensors.hwmon.len(), 1);
    f.file("sys/class/hwmon/hwmon1/name", "nvme");
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(engine.discover().unwrap().sensors.hwmon.len(), 2);
}

#[test]
fn plugins_contribute_inventory_and_telemetry() {
    let f = base_fixture();
    let engine = HardwareEngine::builder()
        .roots(amo_hardware::fs::FsRoots::under(f.base()))
        .access_policy(AccessPolicy::elevated_read_only())
        .inventory_ttl(None)
        .plugin(Arc::new(DemoPlugin))
        .build();
    let inventory = engine.discover().unwrap();
    assert_eq!(inventory.plugins.len(), 1);
    assert_eq!(inventory.plugins[0].name, "demo-inventory");
    let snapshot = engine.collect().unwrap();
    assert_eq!(snapshot.plugins.len(), 1);
    assert_eq!(snapshot.plugins[0].name, "demo-telemetry");

    engine.register_plugin(Arc::new(OtherPlugin));
    assert_eq!(
        engine.plugin_names(),
        vec!["demo".to_string(), "other".to_string()]
    );
    // Registration invalidates the inventory cache.
    let inventory = engine.discover().unwrap();
    assert_eq!(inventory.plugins.len(), 1);
}

#[test]
fn per_category_collectors_work_independently() {
    let f = base_fixture();
    let engine = f.engine();
    assert!(!engine.collect_cpu().cores.is_empty());
    assert!(engine.collect_memory().total.value.unwrap() > 0);
    assert_eq!(engine.collect_storage().len(), 1);
    assert!(!engine.collect_network().is_empty());
    assert!(engine.collect_power().supplies.is_empty());
    assert!(engine.collect_gpus().is_empty());
    assert!(!engine.sensors().hwmon.is_empty());
    assert!(!engine.sensor_readings().is_empty());
}

#[test]
fn documents_are_native_rust_types() {
    let f = base_fixture();
    let engine = f.engine();

    // The whole inventory is a strongly typed Rust value; categories are
    // plain fields and can be passed around by reference.
    let inventory: amo_hardware::models::inventory::Inventory = engine.discover().unwrap();
    let cpu: &amo_hardware::models::cpu::CpuInventory = &inventory.cpu;
    assert_eq!(cpu.logical_threads, Some(1));
    let memory: &amo_hardware::models::memory::MemoryInventory = &inventory.memory;
    assert!(memory.total.value.unwrap() > 0);
    let sensors: &amo_hardware::models::sensors::SensorInventory = &inventory.sensors;
    assert!(!sensors.hwmon.is_empty());

    // Live telemetry is a separate native document.
    let snapshot: amo_hardware::models::telemetry::Snapshot = engine.collect().unwrap();
    let mem: &amo_hardware::models::memory::MemoryTelemetry = &snapshot.memory;
    assert!(mem.total.value.unwrap() > 0);

    // Capabilities are returned directly too.
    let caps: amo_hardware::capabilities::Capabilities = engine.capabilities();
    assert!(!caps.interfaces.is_empty());

    // Native traits only: Clone/PartialEq, no text conversion.
    assert_eq!(inventory.clone(), inventory);
    assert_eq!(snapshot.clone(), snapshot);
}

#[test]
fn capabilities_include_backends_after_discovery() {
    let f = base_fixture();
    let engine = f.engine();
    let _ = engine.discover().unwrap();
    let caps = engine.capabilities();
    assert!(!caps.backends.is_empty());
    assert!(caps.backends.iter().any(|b| b.id == "cpu.proc"));
    assert!(caps.interfaces.contains_key("proc.cpuinfo"));
    assert!(caps.gpu_vendors.iter().any(|v| v.vendor == "amd"));
}

#[test]
fn external_tools_stay_disabled_by_default() {
    let engine = HardwareEngine::new();
    assert!(!engine.config().external_tools.is_enabled());
}

#[test]
fn no_serialization_dependencies() {
    let manifest = std::fs::read_to_string("Cargo.toml").unwrap();
    assert!(
        !manifest.contains("serde"),
        "Cargo.toml must not depend on serde"
    );
    assert!(
        !manifest.contains("json"),
        "Cargo.toml must not depend on JSON crates"
    );

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    rust_files(std::path::Path::new("src"), &mut files);
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        for needle in ["serde", "serde_json", "to_json", "from_json"] {
            assert!(
                !source.contains(needle),
                "{} still references {needle}",
                file.display()
            );
        }
    }
}
