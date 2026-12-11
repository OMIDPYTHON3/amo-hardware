# Architecture

`amo-hardware` is a library, not an application. It is organised as a set of
independent, read-only collectors feeding a shared data model, with an engine
that orchestrates them, caches static information and streams live samples.

```text
                       ┌──────────────────────────────┐
                       │        HardwareEngine        │
                       │  config · cache · plugins    │
                       └───────────┬──────────────────┘
             discover()            │             collect() / monitor()
        ┌──────────────────────────┼──────────────────────────┐
        ▼                          ▼                          ▼
 ┌─────────────┐           ┌──────────────┐           ┌──────────────┐
 │  Inventory  │           │   Snapshot   │           │  Capabilities │
 │  (static)   │           │ (telemetry)  │           │  (interfaces) │
 └──────▲──────┘           └──────▲───────┘           └──────▲───────┘
        │                         │                          │
        └──────────┬──────────────┴──────────┬───────────────┘
                   │                         │
        ┌──────────▼─────────┐     ┌─────────▼──────────┐
        │    Collectors      │     │    GPU backends    │
        │ cpu memory storage │     │ drm nvidia amd     │
        │ network sensors    │     │ intel mali adreno  │
        │ power motherboard  │     │                    │
        │ system             │     │                    │
        └──────────┬─────────┘     └─────────┬──────────┘
                   │                         │
                   └────────────┬────────────┘
                                ▼
                     ┌──────────────────────┐
                     │  ReadOnlyRoot (fs)   │  no write API
                     │  /proc /sys /dev /etc│
                     └──────────────────────┘
                     ┌──────────────────────┐
                     │  ExternalTools       │  allow-list, timeout,
                     │  (disabled by default│  env_clear, no shell
                     └──────────────────────┘
```

## Layers

| Layer | Modules | Responsibility |
|---|---|---|
| Kernel access | `fs`, `syscall`, `nvme`, `backends::hwmon` | Read-only access to procfs/sysfs/devtmpfs, `statvfs`, hwmon enumeration, the single NVMe ioctl |
| Guarded execution | `exec` | Allow-listed external tools with validated arguments and timeouts |
| Parsing | `smbios`, `edid`, `devicetree`, `util::parsers` | Pure functions turning kernel bytes into structured data |
| Collectors | `collectors::*` | Category-specific inventory and telemetry |
| GPU subsystem | `gpu::*` | DRM discovery plus per-vendor backends merged into one device record |
| Data model | `models::*` | Public serde types: inventory, snapshot, metrics, ids |
| Engine | `engine` | Configuration, orchestration, caching, monitoring |
| Extension | `plugins`, `serialization`, `capabilities` | Plugin API, JSON helpers, capability reporting |

## Metric model

Every measurement is a `Metric<T>`:

```text
value: Option<T>            // None unless availability == supported
unit: Unit                  // bytes, celsius, megahertz, watts, ...
source: Source              // sysfs path / procfs path / nvml field / ioctl / derived
timestamp: Option<Timestamp>
availability: Availability  // supported | unsupported | unavailable |
                            // permission_denied | temporarily_unavailable |
                            // hardware_not_detected | error
permission: Permission      // none | elevated | unknown
measurement: MeasurementType// gauge | counter | total | state | static | rate | latency
error: Option<String>
```

This model is the reason unreadable values are never zero: the constructor for
a failed read leaves `value` as `None` and records why. Serialization keeps the
distinction visible:

```json
{
  "value": null,
  "unit": "celsius",
  "source": { "kind": "sysfs", "path": "/sys/class/hwmon/hwmon0/temp1_input" },
  "availability": "permission_denied",
  "permission": "elevated",
  "measurement": "gauge"
}
```

## Collectors

Each collector is a plain module with two entry points:

```rust
pub fn collect_inventory(ctx: &Ctx) -> SomeCategory;
pub fn collect_telemetry(ctx: &Ctx) -> SomeCategoryTelemetry;
```

`Ctx` carries the `ReadOnlyRoot`, the external-tool runner, parsed name
databases, a timestamp and shared `CollectorState`. Collectors never fail the
whole scan: missing files become unsupported metrics, denied files become
`permission_denied`, and disappearing devices are tolerated (every read returns
an `Option`/`io::Result`).

### Sampling state and rates

Counters (`/proc/stat`, `/sys/block/*/stat`, network statistics, RAPL energy)
are monotonic. `CollectorState` stores the previous sample under mutexes;
`counter_rate` and `utilization` are pure functions that guard against counter
resets and zero time deltas. The first `collect()` has no previous state, so
rate metrics are `unavailable`; subsequent calls (or the monitor) produce real
rates. CPU utilization additionally does a 20 ms double read on the very first
call so a single snapshot is still useful.

## GPU subsystem

`gpu::drm::cards()` enumerates `/sys/class/drm/cardN` and resolves the device,
PCI address, driver, device-tree node, render node and hwmon. Vendor backends
then enrich the same device record:

- **NVIDIA** – NVML (`nvml-wrapper`, library loaded at runtime) merged with the
  DRM card by PCI address; DRM-only cards still report identity, driver, VRAM
  when exposed and PCIe link.
- **AMD** – amdgpu sysfs (VRAM/GTT, busy percent, DPM clocks, hwmon) plus KFD
  topology for the `gfx` architecture (ROCm's kernel interface).
- **Intel** – i915/xe RPS frequencies, VRAM when exposed, hwmon.
- **ARM Mali** – device-tree compatible strings plus devfreq.
- **Qualcomm Adreno** – KGSL sysfs plus devicetree.
- **Broadcom V3D** – DRM/devicetree identification (Raspberry Pi).

A metric is only marked supported when a file or API actually returned it.
Vendor modules therefore probe paths and leave the rest `unsupported`.

## Inventory caching

Static inventory is expensive compared to a telemetry tick. `HardwareEngine`
caches the last `Inventory` with an optional TTL (default 30 s, `None` = keep
until invalidated). `collect()` reuses the cached GPU device list so a monitor
never rescans hardware. `invalidate_cache()` and `refresh()` force a rescan.

## Monitoring

`monitor()` spawns exactly one worker thread. It primes the inventory, collects
a snapshot every interval, and sends it over an `mpsc` channel. The worker
sleeps in 50 ms slices so `stop()`/`Drop` join promptly. There is no polling when
no monitor is running, and `Monitor::drop` always stops and joins the thread.
`MonitorConfig` currently has a single interval; independent scheduling is
available by running separate monitors (or calling the per-category methods
`collect_cpu`, `collect_storage`, ... ) at different cadences.

## Extension

Plugins implement `HardwarePlugin` and receive a `PluginContext` with read-only
filesystem access. They return `PluginRecord`s (category, name, string
attributes, `Metric<f64>` list) which are embedded in the documents. Plugin
failures are isolated and reported in `errors`. The plugin API does not depend
on internal collector types.

## Read-only enforcement

- `ReadOnlyRoot` exposes only read operations; there is no write method to call.
- Production code contains no write-capable filesystem/process API; this is
  enforced by an executable test (`tests/read_only_security.rs`) that scans the
  sources with the test modules stripped.
- The NVMe module opens `O_RDONLY` and issues exactly one admin command
  (Get Log Page 0x02). No other module calls `ioctl`.
- External tools: allow-listed absolute binaries, argument shapes validated per
  tool, `env_clear()`, no shell, timeout and output cap.
- Normal mode refuses root-only files even when the process is root, unless
  `AccessPolicy::allow_elevated_readonly` is set explicitly.

## Testing

- Unit tests next to each parser (pure functions, captured kernel output).
- Integration tests build mock `/proc`/`/sys` trees in temporary directories
  with realistic permissions and exercise the full engine: x86_64 desktop,
  Raspberry Pi 4 (ARM64), AMD/KFD, Qualcomm/KGSL, ARM Mali, permission-denied
  scenarios, JSON round-trips, monitoring and read-only guarantees.
- Cross-architecture compilation is checked with `cargo check --target` for
  both x86_64 and aarch64.
