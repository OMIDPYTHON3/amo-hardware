# API

The crate exports a small stable surface. Everything is documented on
[docs.rs](https://docs.rs/amo-hardware) via rustdoc.

## Stability tiers

| Tier | Items | Guarantee |
|---|---|---|
| **Stable** | `HardwareEngine`, builder, `Monitor`, `AccessPolicy`, `ExternalTools`, `models::*`, `Metric`, `plugins::*`, `serialization::*`, `Capabilities`, `Error` | Semver-protected public API |
| **Advanced** | `collectors::*`, `gpu::*`, `backends::*`, `smbios`, `edid`, `devicetree`, `vendor::*`, `fs::ReadOnlyRoot`, `nvme` | Public for extension and testing; may change between minor releases |

## Engine

```rust
use amo_hardware::HardwareEngine;

fn main() -> amo_hardware::Result<()> {
    let engine = HardwareEngine::new();

    let inventory = engine.discover()?;   // static inventory, cached
    let snapshot = engine.collect()?;      // live telemetry
    let caps = engine.capabilities();      // interfaces & backends

    println!("{} {}", inventory.cpu.architecture, snapshot.memory.total.value.unwrap_or(0));
    println!("hwmon available: {}", caps.has("sys.hwmon"));
    Ok(())
}
```

| Method | Returns | Description |
|---|---|---|
| `HardwareEngine::new()` | `HardwareEngine` | Default configuration |
| `HardwareEngine::builder()` | `HardwareEngineBuilder` | Custom configuration |
| `discover()` | `Result<Inventory>` | Full static inventory (cached) |
| `refresh()` | `Result<Inventory>` | Invalidate cache and rescan |
| `invalidate_cache()` | `()` | Drop cached inventory |
| `collect()` | `Result<Snapshot>` | Full telemetry snapshot |
| `capabilities()` | `Capabilities` | Kernel interface and backend availability |
| `sensors()` | `SensorInventory` | Sensor descriptors |
| `sensor_readings()` | `Vec<SensorReading>` | Live sensor values |
| `collect_cpu()` | `CpuTelemetry` | Independent per-category collectors |
| `collect_memory()` | `MemoryTelemetry` | |
| `collect_storage()` | `Vec<StorageTelemetry>` | |
| `collect_network()` | `Vec<NetworkTelemetry>` | |
| `collect_power()` | `PowerTelemetry` | |
| `collect_gpus()` | `Vec<GpuTelemetry>` | |
| `inventory_json()` / `snapshot_json()` / `capabilities_json()` | `Result<String>` | JSON helpers |
| `monitor(interval)` / `monitor_with(config)` | `Monitor` | Continuous collection |
| `register_plugin(Arc<dyn HardwarePlugin>)` | `()` | Runtime plugin registration |
| `plugin_names()` | `Vec<String>` | Registered plugins |
| `config()` / `fs()` | `&EngineConfig` / `&ReadOnlyRoot` | Effective configuration |

## Builder

```rust
use amo_hardware::HardwareEngine;
use amo_hardware::access::AccessPolicy;
use amo_hardware::exec::ExternalTools;
use amo_hardware::fs::FsRoots;
use amo_hardware::collectors::network::NetworkProbeConfig;

let engine = HardwareEngine::builder()
    .access_policy(AccessPolicy::elevated_read_only())
    .external_tools(ExternalTools::enabled())
    .network_probe(Some(NetworkProbeConfig::new("1.1.1.1", 443)))
    .inventory_ttl(None)                     // cache until invalidated
    .roots(FsRoots::system())                // or a mock tree in tests
    .build();
```

| Method | Description |
|---|---|
| `access_policy(AccessPolicy)` | Read access policy |
| `roots(FsRoots)` | `/proc`, `/sys`, `/dev`, `/etc`, `/run` roots |
| `external_tools(ExternalTools)` | Allow-listed read-only tools |
| `network_probe(Option<NetworkProbeConfig>)` | Optional TCP latency/loss probe |
| `inventory_ttl(Option<Duration>)` | Inventory cache lifetime (default 30 s) |
| `plugin(Arc<dyn HardwarePlugin>)` | Register a plugin |
| `build()` | `HardwareEngine` |

## Access policy

```rust
use amo_hardware::access::AccessPolicy;

let normal = AccessPolicy::normal();             // default
let elevated = AccessPolicy::elevated_read_only() // read root-only files
    .with_external_commands(true)                // allow-listed tools only
    .with_network_probe(true)                    // TCP probe only
    .with_device_io(false);                      // no block-device ioctls
```

There is no write permission: the type has no field or method that enables a
write. `elevated_read_only` only affects reads of root-only kernel files.

## Monitoring

```rust
use amo_hardware::HardwareEngine;
use std::time::Duration;

let engine = HardwareEngine::new();
let monitor = engine.monitor(Duration::from_millis(500));
let snapshot = monitor.recv_timeout(Duration::from_secs(5)).unwrap();
println!("gpus: {}", snapshot.gpus.len());
drop(monitor); // stops and joins the worker thread
```

`Monitor::{recv, recv_timeout, try_recv, stop, join, is_running}`.
`MonitorConfig::new(interval)` clamps the interval to at least 10 ms.

## Metric model

```rust
use amo_hardware::models::metric::{Availability, Metric, Source, Unit};

let m: Metric<f64> = Metric::supported(42.0, Unit::Celsius, Source::sysfs("/sys/class/hwmon/hwmon0/temp1_input"));
assert_eq!(m.availability, Availability::Supported);

let denied: Metric<f64> = Metric::permission_denied(Unit::Celsius, Source::sysfs("/sys/class/hwmon/hwmon0/temp1_input"));
assert_eq!(denied.value, None);   // never 0
```

| Availability | Meaning |
|---|---|
| `supported` | Value present |
| `unsupported` | Hardware/driver does not expose it |
| `unavailable` | Interface exists but no value right now |
| `permission_denied` | Needs privileges the process lacks |
| `temporarily_unavailable` | Busy / hot-unplug / retryable |
| `hardware_not_detected` | No matching device |
| `error` | Backend error (message in `error`) |

Units: `none`, `percent`, `bytes`, `bytes_per_second`, `megabits_per_second`,
`hertz`, `megahertz`, `watts`, `volts`, `amperes`, `celsius`, `rpm`, `seconds`,
`milliseconds`, `joules`, `watt_hours`, `ampere_hours`, `count`, `ratio`,
`decibel_milliwatt`, `state`.

Measurement types: `gauge`, `counter`, `total`, `state`, `static`, `rate`,
`latency`.

## Documents

`Inventory` and `Snapshot` are plain serde types; every category is also
serializable on its own.

```rust
use amo_hardware::HardwareEngine;

let engine = HardwareEngine::new();
let inventory = engine.discover().unwrap();
let cpu_json = serde_json::to_string(&inventory.cpu).unwrap();
let inventory_json = serde_json::to_string(&inventory).unwrap();
```

Schema versions are embedded in the documents:

- `amo-hardware/inventory/v1`
- `amo-hardware/snapshot/v1`

Top-level inventory keys: `schema_version`, `generated_at`, `system`, `cpu`,
`gpus`, `memory`, `storage`, `network`, `motherboard`, `sensors`, `power`,
`capabilities`, `plugins` (optional), `errors` (optional).

Top-level snapshot keys: `schema_version`, `captured_at`, `system`, `cpu`,
`gpus`, `memory`, `storage`, `network`, `sensors`, `power`, `plugins`
(optional), `errors` (optional).

A metric serializes as:

```json
{
  "value": 42.0,
  "unit": "celsius",
  "source": { "kind": "sysfs", "path": "/sys/class/hwmon/hwmon0/temp1_input" },
  "timestamp": "2026-12-11T12:00:00.000Z",
  "availability": "supported",
  "permission": "none",
  "measurement": "gauge"
}
```

`timestamp` and `error` are omitted when absent; `value` is present but `null`
when no value could be read.

## Plugins

```rust
use amo_hardware::plugins::{HardwarePlugin, PluginContext, PluginError};
use amo_hardware::models::plugin::PluginRecord;

struct MyPlugin;

impl HardwarePlugin for MyPlugin {
    fn name(&self) -> &str { "my-plugin" }
    fn version(&self) -> &str { "1.0.0" }

    fn inventory(&self, ctx: &PluginContext<'_>) -> Result<Vec<PluginRecord>, PluginError> {
        let kernel = ctx.fs().read_trimmed(&ctx.fs().proc_path("sys/kernel/osrelease"));
        let _ = kernel;
        Ok(Vec::new())
    }
}
```

`PluginContext` exposes only read-only filesystem access and the collection
timestamp. Plugin failures are isolated and recorded in `inventory.errors` /
`snapshot.errors` as `BackendError { backend, category, message, availability }`.

## External tools

```rust
use amo_hardware::exec::{ExternalTools, Tool};

let tools = ExternalTools::enabled().with_timeout(std::time::Duration::from_secs(3));
// Arguments are validated against a per-tool allow-list; this call would be denied:
let denied = tools.run(Tool::Lspci, &["-nn; reboot"]);
assert!(denied.is_err());
```

Tools: `lspci`, `iw`, `smartctl`, `nvme`, `ethtool`, `vcgencmd`. Only absolute
binaries from fixed candidate paths are executed, with `env_clear()`, no shell,
a timeout and an output cap.

## Serialization helpers

```rust
use amo_hardware::serialization::{to_json_pretty, from_json, SCHEMA_VERSION};

let value = serde_json::json!({"a": 1});
let text = to_json_pretty(&value).unwrap();
let back: serde_json::Value = from_json(&text).unwrap();
assert_eq!(value, back);
assert_eq!(SCHEMA_VERSION, "amo-hardware/v1");
```

`ErrorDocument::new(&error)` produces a machine-readable error payload with
`schema_version`, `kind` and `message`.
