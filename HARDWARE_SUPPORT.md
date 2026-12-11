# Hardware support

This document is a capability matrix, not a marketing list. It records what the
code actually implements and how it was verified.

## Legend

| Symbol | Meaning |
|---|---|
| ✅ | Implemented and verified by unit/integration tests (mock kernel trees). Where marked "real", also verified on the live system. |
| 🟡 | Implemented, but needs hardware, a driver or privileges that were not available in the build environment. Not verified end-to-end. |
| ⛔ | Not exposed through a stable read-only interface (or not implemented). The engine reports the metric as `unsupported`; it never invents a value. |

The build/verification environment was a sandboxed ARM64 Linux container: `/proc`
was partially readable and `/sys` was not accessible at all. Every `/sys`
backend was therefore verified against mocked sysfs trees (x86_64 desktop,
Raspberry Pi 4, AMD GPU + KFD, Qualcomm KGSL, ARM Mali), not against physical
hardware. This is stated honestly rather than claiming full hardware support.

## CPU

| Capability | Status | Source |
|---|---|---|
| Vendor, model, family/model/stepping, ARM implementer/part | ✅ | `/proc/cpuinfo` + tables |
| Architecture, logical threads, physical cores, sockets | ✅ | cpuinfo, `/sys/devices/system/cpu/cpu*/topology` |
| Topology (package, core, die, cluster, siblings) | ✅ | sysfs topology |
| Cache hierarchy (L1d/L1i/L2/L3, ways, sets, line size) | ✅ | `/sys/devices/system/cpu/cpu0/cache/index*` |
| ISA features / flags | ✅ | cpuinfo `flags` / `Features` |
| Microcode revision | ✅ | `/sys/.../microcode/version`, cpuinfo |
| Minimum / maximum / current frequency | ✅ | cpufreq, x86 `cpu MHz` |
| Per-core utilization | ✅ | `/proc/stat` deltas |
| Per-core frequency | ✅ | cpufreq / cpuinfo |
| Temperature (package and per-core when labelled) | ✅ | hwmon `coretemp`, `k10temp`, `zenpower`, `cpu_thermal`; thermal zones |
| Package power | 🟡 | hwmon `power*_input`, or RAPL energy delta (needs a second sample) |
| PL1 / PL2 power limits | ✅ | `/sys/class/powercap/intel-rapl:0/constraint_*_power_limit_uw` |
| Voltage | 🟡 | Only when hwmon exposes a labelled CPU rail (`Vcore`, ...) |
| Throttling counters, turbo state, governor, EPP | ✅ | `thermal_throttle`, `cpufreq`, `intel_pstate` |
| Active throttling flag | ✅ | Derived from counter deltas between samples |
| NUMA nodes, CPU lists, distances, node memory | ✅ | `/sys/devices/system/node` |

## GPU

One device record per physical GPU, merged from DRM and vendor backends.

### NVIDIA (NVML + DRM)

| Capability | Status |
|---|---|
| Model, architecture, driver version, VBIOS, PCI ids | ✅ via `nvml-wrapper` (runtime-loaded) / DRM |
| VRAM total/used/free | ✅ |
| GPU and memory utilization | ✅ |
| Core/memory clocks, temperature, power, power limit | ✅ |
| Fan RPM and percent | ✅ |
| Performance state, throttle reasons | ✅ |
| PCIe generation/width (current and max) | ✅ |
| Fallback without `libnvidia-ml.so`: DRM identity, driver, PCIe, hwmon | 🟡 |

### AMD (amdgpu + KFD)

| Capability | Status |
|---|---|
| Model (`product_name`/pci.ids), driver version, VBIOS | ✅ |
| Architecture from KFD `gfx_target_version` (gfx900…gfx1201) | ✅ |
| VRAM and GTT total/used, free | ✅ |
| GPU / memory busy percent | ✅ |
| Core (SCLK) and memory (MCLK) clock, DPM state | ✅ |
| Temperature, power, fan, power cap | ✅ via hwmon |
| PCIe link | ✅ |
| Throttling reasons | ⛔ not a stable sysfs ABI (would need binary `gpu_metrics`) |

### Intel (i915 / xe)

| Capability | Status |
|---|---|
| Model (pci.ids), driver version | ✅ |
| RPS current/min/max frequency | 🟡 path layout varies by kernel (`gt/gt0/rps`, legacy `gt_*_freq_mhz`) |
| VRAM total/used (discrete Arc, when TTM exposes it) | 🟡 |
| Temperature, power, energy, fan | 🟡 via hwmon |
| Engine utilization | ⛔ only per-process fdinfo / debugfs, not a stable sysfs ABI |
| Integrated/discrete classification | 🟡 heuristic (VRAM presence) |

### ARM Mali

| Capability | Status |
|---|---|
| Model from device-tree compatible strings (G710, G78, T860, Bifrost…) | ✅ |
| Driver name/version | ✅ |
| Current/max frequency via devfreq | ✅ |
| Utilization (when devfreq exposes `load`, `utilisation`, …) | 🟡 otherwise ⛔ |
| Temperature | 🟡 hwmon/thermal zone when present |

### Qualcomm Adreno

| Capability | Status |
|---|---|
| Model (`gpu_model` or `qcom,adreno-NNN`) | ✅ |
| Busy percentage | ✅ KGSL |
| Current frequency via KGSL devfreq | ✅ |
| Temperature | 🟡 when exposed |
| Memory / power | ⛔ KGSL exposes no stable read-only counters for these |

### Broadcom VideoCore (Raspberry Pi)

| Capability | Status |
|---|---|
| Model (VideoCore VI/VII), V3D driver, integrated flag | ✅ |
| Frequency | 🟡 devfreq when present |
| Utilization / power / temperature | 🟡 hwmon/thermal when present |

## Memory

| Capability | Status | Source |
|---|---|---|
| Total / used / available / free / buffers / cache / slab / dirty | ✅ | `/proc/meminfo` |
| Swap total/used/free | ✅ | meminfo, `/proc/swaps` (when readable) |
| Per-NUMA-node memory | ✅ | `/sys/devices/system/node/node*/meminfo` |
| DIMM locator, bank, manufacturer, part, serial, size, type, speed, rank, voltage | ✅ | Raw SMBIOS type 17 |
| Memory type summary, error correction, slot count | ✅ | SMBIOS types 16/17 |
| EDAC DIMMs (fallback) | ✅ | `/sys/devices/system/edac/mc/mc*/dimm*` |
| Memory channels, timings | ⛔ not reliably exposed read-only |

## Storage

| Capability | Status | Source |
|---|---|---|
| Block devices, capacity, logical/physical block size, removable, rotational | ✅ | `/sys/block`, `/sys/class/block` |
| Vendor, model, firmware, serial | ✅ | sysfs device attributes |
| HDD / SATA SSD / NVMe / USB / eMMC / optical / virtual classification | ✅ | sysfs topology + rotational |
| Interface (sata, nvme, usb, mmc, virtio, scsi) | ✅ | resolved device path |
| Partitions and mount points | ✅ | sysfs + `/proc/mounts` |
| Mounted filesystem total/available/used | ✅ | `statvfs(2)` (read-only) |
| NVMe controller: model, serial, firmware, transport, state, queues, NQN | ✅ | `/sys/class/nvme/nvme0` |
| NVMe SMART: health, temperature, wear, power-on hours, power cycles, unsafe shutdowns, media errors, error log, data read/written, spare | ✅ parser / 🟡 ioctl needs root |
| SATA/USB SMART (health, temperature, hours, wear) | 🟡 optional `smartctl` fallback (`--external-tools`) |
| Temperature | ✅ hwmon (`nvme`, `drivetemp`, …) |
| Read/write bytes, IOPS, throughput | ✅ counters; rates from the second sample |
| Average read/write latency | ✅ from `/sys/block/*/stat` ticks |
| Device busy utilization | ✅ from `io_ticks` deltas |

## Network

| Capability | Status | Source |
|---|---|---|
| Interfaces, MAC, MTU, operstate, carrier, duplex | ✅ | `/sys/class/net` |
| Driver, PCI/USB ids, vendor/model names | ✅ | sysfs + `pci.ids`/`usb.ids` when installed |
| Link speed | ✅ when the driver reports it |
| Ethernet / Wi-Fi / loopback / virtual / cellular classification | ✅ | sysfs |
| RX/TX bytes, packets, errors, drops | ✅ | statistics, `/proc/net/dev` fallback |
| Download/upload rate and packets/s | ✅ second sample onward |
| Wi-Fi signal and link quality | ✅ | `/proc/net/wireless` |
| Wi-Fi SSID and bitrate | 🟡 require `iw` (`--external-tools`) |
| Bluetooth controllers | ✅ | `/sys/class/bluetooth` |
| TCP latency and packet loss probe | 🟡 opt-in, needs a configured target |

## Sensors and power

| Capability | Status |
|---|---|
| Every hwmon input (temperature, voltage, fan, power, current, energy, humidity, frequency) with labels, max, crit, alarm | ✅ |
| Thermal zones, type, policy, trip points | ✅ |
| Chip classification (CPU/GPU/motherboard/storage/battery/network) | ✅ |
| Batteries: status, capacity, health, cycles, voltage, current, power, energy, charge, temperature | 🟡 path implemented, no battery in the build environment |
| AC/USB adapters: online, voltage, current | ✅ |
| RAPL/powercap energy counters, derived power, PL1/PL2 | ✅ |
| Battery health / cycle count | 🟡 driver dependent |

## Motherboard, firmware and buses

| Capability | Status |
|---|---|
| DMI strings: board, BIOS, product, chassis, serial, UUID | ✅ `/sys/class/dmi/id` |
| Raw SMBIOS: BIOS, system, processors, caches, memory arrays, DIMMs | ✅ native parser |
| PCI devices: address, ids, class/subclass, subsystem, driver, NUMA, IRQ | ✅ |
| USB devices: ids, strings, speed, version, bus/device, driver | ✅ |
| Displays: connector status, EDID manufacturer/model/serial/year/size/preferred mode | ✅ |
| Audio devices | ✅ `/proc/asound/cards` + PCI multimedia class |
| Chipset identification (host bridge) | ✅ |
| `pci.ids` / `usb.ids` full name databases | 🟡 loaded at runtime when installed; built-in vendor table otherwise |

## System

| Capability | Status |
|---|---|
| Distribution (os-release), kernel release/build, hostname, architecture | ✅ |
| Uptime, idle, load average, processes, boot time | ✅ |
| Virtualization / hypervisor detection (KVM, VMware, VirtualBox, Xen, Hyper-V, QEMU, cloud) | ✅ |
| Container detection (docker, podman, lxc, kubepods, containerd) | ✅ best effort |
| SoC identification and Raspberry Pi detection | ✅ device tree |
| Kernel modules | ✅ `/proc/modules` when readable |
| Available hardware interfaces | ✅ capability report |

## Permissions

| Interface | Typical access |
|---|---|
| `/proc/cpuinfo`, `meminfo`, `/sys/class/hwmon`, `thermal`, `drm`, `net`, `block`, DMI id strings | world-readable |
| Raw SMBIOS table, NVMe `/dev/nvme*`, `/proc/net/dev` in containers, RAPL on some kernels | root / `CAP_SYS_ADMIN` or container policy |
| EDID | world-readable when the connector is connected |

Normal user mode reports denied files as `permission_denied`. Elevated
read-only mode only changes *reads*; it never escalates privileges and never
writes anything.

## Distribution support

No distribution-specific configuration is used. Everything comes from kernel
ABIs (`/proc`, `/sys`, DMI, device tree, DRM, hwmon, powercap) and standard
`/etc/os-release`. Optional name databases (`pci.ids`, `usb.ids`) are searched in
the common paths used by Debian/Ubuntu, Fedora, Arch and openSUSE.
