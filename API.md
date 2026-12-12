# API

`amo-hardware` exposes hardware data exclusively as native Rust types
(structs, enums, traits). There is no serialization layer, no text format and no
configuration file format: applications consume the structures directly, move
them between threads, store them in their own databases or render them however
they like.

The full reference is on [docs.rs](https://docs.rs/amo-hardware) via rustdoc.

## Stability tiers

| Tier | Items | Guarantee |
|---|---|---|
| **Stable** | `HardwareEngine`, builder, `Monitor`, `AccessPolicy`, `ExternalTools`, `models::*`, `Metric`, `plugins::*`, `Capabilities`, `Error` | Semver-protected public API |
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
| `monitor(interval)` / `monitor_with(config)` | `Monitor` | Continuous collection |
| `register_plugin(Arc<dyn HardwarePlugin>)` | `()` | Runtime plugin registration |
| `plugin_names()` | `Vec<String>` | Registered plugins |
| `config()` / `fs()` | `&EngineConfig` / `&ReadOnlyRoot` | Effective configuration |

## Builder

```rust
use amo_hardware::HardwareEngine;
use amo_hardware::access::AccessPolicy;
use amo_hardware::collectors::network::NetworkProbeConfig;
use amo_hardware::exec::ExternalTools;
use amo_hardware::fs::FsRoots;

let engine = HardwareEngine::builder()
    .access_policy(AccessPolicy::elevated_read_only())
    .external_tools(ExternalTools::enabled())
    .network_probe(Some(NetworkProbeConfig::new("1.1.1.1", 443)))
    .inventory_ttl(None)          // cache until invalidated
    .roots(FsRoots::system())     // or a mock tree in tests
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

let normal = AccessPolicy::normal();              // default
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

Every measurement is a `Metric<T>`:

```rust
use amo_hardware::models::metric::{Availability, Metric, Source, Unit};

let m: Metric<f64> = Metric::supported(
    42.0,
    Unit::Celsius,
    Source::sysfs("/sys/class/hwmon/hwmon0/temp1_input"),
);
assert_eq!(m.availability, Availability::Supported);
assert_eq!(m.value, Some(42.0));

let denied: Metric<f64> = Metric::permission_denied(
    Unit::Celsius,
    Source::sysfs("/sys/class/hwmon/hwmon0/temp1_input"),
);
assert_eq!(denied.value, None); // never 0
```

```rust
pub struct Metric<T> {
    pub value: Option<T>,
    pub unit: Unit,
    pub source: Source,
    pub timestamp: Option<Timestamp>,
    pub availability: Availability,
    pub permission: Permission,
    pub measurement: MeasurementType,
    pub error: Option<String>,
}
```

| Availability | Meaning |
|---|---|
| `Supported` | Value present |
| `Unsupported` | Hardware/driver does not expose it |
| `Unavailable` | Interface exists but no value right now |
| `PermissionDenied` | Needs privileges the process lacks |
| `TemporarilyUnavailable` | Busy / hot-unplug / retryable |
| `HardwareNotDetected` | No matching device |
| `Error` | Backend error (message in `error`) |

Units: `None`, `Percent`, `Bytes`, `BytesPerSecond`, `MegabitsPerSecond`,
`Hertz`, `Megahertz`, `Watts`, `Volts`, `Amperes`, `Celsius`, `Rpm`, `Seconds`,
`Milliseconds`, `Joules`, `WattHours`, `AmpereHours`, `Count`, `Ratio`,
`DecibelMilliwatt`, `State`.

Measurement types: `Gauge`, `Counter`, `Total`, `State`, `Static`, `Rate`,
`Latency`.

Pattern matching on availability is the intended way to handle missing data:

```rust
use amo_hardware::models::metric::{Availability, Metric};

fn describe(usage: &Metric<f64>) {
    match usage.availability {
        Availability::Supported => println!("{:?} %", usage.value),
        Availability::PermissionDenied => println!("needs elevated read access"),
        other => println!("not available: {other:?}"),
    }
}
```

## Documents

`Inventory` (static) and `Snapshot` (live) are plain Rust structs and are kept
strictly separate. Every category is a public field and is also usable on its
own (`inventory.cpu`, `snapshot.memory`, `inventory.sensors.hwmon`, ...).

```rust
use amo_hardware::HardwareEngine;

let engine = HardwareEngine::new();
let inventory = engine.discover().unwrap();
let cpu = &inventory.cpu;             // &CpuInventory
let dimms = &inventory.memory.modules; // &Vec<MemoryModule>
println!("{} cpus, {} dimms", inventory.cpu.cores.len(), dimms.len());
```

### `Inventory` fields

`generated_at: Timestamp`, `system: SystemInfo`, `cpu: CpuInventory`,
`gpus: Vec<GpuDevice>`, `memory: MemoryInventory`,
`storage: StorageInventory`, `network: NetworkInventory`,
`motherboard: MotherboardInventory`, `sensors: SensorInventory`,
`power: PowerInventory`, `capabilities: Capabilities`,
`plugins: Vec<PluginRecord>`, `errors: Vec<BackendError>`.

### `Snapshot` fields

`captured_at: Timestamp`, `system: SystemTelemetry`, `cpu: CpuTelemetry`,
`gpus: Vec<GpuTelemetry>`, `memory: MemoryTelemetry`,
`storage: Vec<StorageTelemetry>`, `network: Vec<NetworkTelemetry>`,
`sensors: Vec<SensorReading>`, `power: PowerTelemetry`,
`plugins: Vec<PluginRecord>`, `errors: Vec<BackendError>`.

All types implement `Debug`, `Clone` and `PartialEq` where meaningful, so they
can be logged, cloned into caches or compared in tests without any conversion.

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
// Arguments are validated against a per-tool allow-list; this call is denied:
let denied = tools.run(Tool::Lspci, &["-nn; reboot"]);
assert!(denied.is_err());
```

Tools: `lspci`, `iw`, `smartctl`, `nvme`, `ethtool`, `vcgencmd`. Only absolute
binaries from fixed candidate paths are executed, with `env_clear()`, no shell,
a timeout and an output cap.

## Device access

`models::gpu::{GpuDevice, GpuTelemetry}`, `models::storage::StorageDevice` and
the sensor types are ordinary structs. `Metric<T>` values for byte counts are
`u64` bytes, temperatures are `f64` Celsius, frequencies `u64` MHz, and so on –
raw values in SI units with no formatting applied.
