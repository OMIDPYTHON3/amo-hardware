//! Public engine API: builder, inventory caching, plugins, per-category
//! collectors and JSON helpers.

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
fn json_helpers_produce_versioned_documents() {
    let f = base_fixture();
    let engine = f.engine();
    let inventory: serde_json::Value =
        serde_json::from_str(&engine.inventory_json().unwrap()).unwrap();
    assert_eq!(inventory["schema_version"], "amo-hardware/inventory/v1");
    for key in [
        "system",
        "cpu",
        "gpus",
        "memory",
        "storage",
        "network",
        "motherboard",
        "sensors",
        "power",
        "capabilities",
    ] {
        assert!(inventory.get(key).is_some(), "missing category {key}");
    }
    let snapshot: serde_json::Value =
        serde_json::from_str(&engine.snapshot_json().unwrap()).unwrap();
    assert_eq!(snapshot["schema_version"], "amo-hardware/snapshot/v1");
    assert!(snapshot.get("cpu").is_some());
    let caps: serde_json::Value =
        serde_json::from_str(&engine.capabilities_json().unwrap()).unwrap();
    assert!(caps.get("interfaces").is_some());

    // Individual categories serialize independently.
    let cpu = engine.discover().unwrap().cpu;
    let json = serde_json::to_string(&cpu).unwrap();
    assert!(json.contains("logical_threads"));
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
