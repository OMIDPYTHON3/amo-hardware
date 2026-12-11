# Security

`amo-hardware` is a read-only hardware detection library. This document states
the guarantees, how they are enforced, and what they do not cover.

## Guarantees

1. **No writes to the system.** The engine never writes to `/proc`, `/sys`,
   `/dev`, firmware or hardware registers; never changes frequencies, voltages,
   power limits, fan speeds or kernel parameters; never loads/unloads modules;
   never installs packages or drivers; never runs stress tests.
2. **No privilege escalation.** The engine never calls `setuid`/`setgid`, never
   invokes `sudo`, and never asks for root. If the process already runs as root,
   it still performs only read operations.
3. **No arbitrary command execution.** External tools are disabled by default.
   When enabled they are restricted to a fixed allow-list of binaries, exact
   argument shapes, a timeout, an output cap, a cleared environment and no
   shell.
4. **No network activity by default.** The only network feature is an opt-in
   TCP connect probe used to estimate latency and packet loss; it sends no
   payload.

## How the guarantees are enforced

| Mechanism | Where |
|---|---|
| `ReadOnlyRoot` exposes only read methods (`read_string`, `read_bytes`, `read_dir`, `read_link`, `metadata`, `statvfs`, ...) | `src/fs.rs` |
| Access policy has no write switch; elevated mode affects reads only | `src/access.rs` |
| No write-capable API in production code (executable source scan) | `tests/read_only_security.rs` |
| Device access opens `O_RDONLY` and issues exactly one admin command, NVMe Get Log Page (read-only) | `src/nvme.rs` |
| No other `ioctl` anywhere | `tests/read_only_security.rs` |
| External command allow-list, argument validation, timeout, no shell | `src/exec.rs` |
| Mock filesystem fingerprint unchanged after repeated scans | `tests/mock_x86_64_desktop.rs`, `tests/read_only_security.rs` |

The source scan strips `#[cfg(test)]` modules (tests are allowed to create
fixtures) and then rejects `std::fs::write`, `File::create`, `OpenOptions`,
`remove_*`, `rename`, `set_permissions`, `create_dir`, `symlink`, `libc::write`,
`libc::unlink`, `libc::mount`, `libc::init_module` and similar APIs.

## Access policy

| Mode | Behaviour |
|---|---|
| Normal (default) | Kernel interfaces that a regular user can read. When the process happens to be root, files without a world-read bit are still reported as `permission_denied`. |
| Elevated read-only (opt-in) | Additionally reads root-only kernel files (`/sys/firmware/dmi/tables/DMI`, `/dev/nvme*`, RAPL constraints). No writes, no command execution change. |

Root-only interfaces are reported through the metric availability model:
`permission_denied` with `permission: elevated`, never as zero.

## External tools

Allowed tools and argument shapes:

| Tool | Allowed arguments |
|---|---|
| `lspci` | none, `-nn`, `-nnk`, `-Dnn`, `-Dnnk`, `-mmnn` |
| `iw` | `dev`, `dev <iface> link` |
| `smartctl` | `-a/-H/-i/-A/-j` on a `/dev/...` node, optionally `-j` first |
| `nvme` | `list`, `smart-log/id-ctrl/id-ns <dev>` |
| `ethtool` | `-i/-S <iface>`, `<iface>` |
| `vcgencmd` | `measure_temp`, `get_throttled`, `measure_volts`, `measure_clock arm/core/v3d/h264` |

Interface and device names are restricted to a conservative character set;
path traversal and shell metacharacters are rejected. The binaries must live in
fixed absolute paths (`/usr/bin`, `/usr/sbin`, `/bin`, `/sbin`).

## Plugins

Plugins are **trusted code**. The engine hands them a read-only filesystem
handle and isolates their failures, but Rust cannot sandbox a plugin that calls
`std::fs` directly. Only load plugins you trust, exactly like any other Rust
dependency.

## Threat model and limitations

- **Trusted kernel interfaces.** sysfs/procfs contents are assumed to be kernel
  provided. The engine parses them defensively (bounded loops, no panics on
  truncated data, no unbounded allocations from file content), but it is not a
  security boundary against a malicious root-owned filesystem.
- **TOCTOU.** Hardware can disappear between `read_dir` and `read`; every
  collector tolerates errors and records availability instead of panicking.
- **Blocking interfaces.** A hung kernel driver can block a read. External
  commands have a timeout; raw kernel reads cannot be timed out from userspace.
- **Device ioctls.** Only the NVMe SMART log page is read, and only when
  `AccessPolicy::allow_device_io` is true (default).
- **Denial of service is out of scope.** Running as root against a malicious
  sysfs is not a supported scenario; normal user mode is the default.

## Reporting

Please report vulnerabilities privately to the maintainers rather than opening
a public issue. Include the version, a reproduction, and the observed impact.
