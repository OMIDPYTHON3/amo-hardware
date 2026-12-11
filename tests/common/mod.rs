//! Shared helpers for integration tests: a mock Linux filesystem tree with
//! realistic file permissions, plus SMBIOS and EDID fixture builders.
//!
//! Every fixture lives in a temporary directory; no test touches the real
//! system or requires physical hardware.

#![allow(dead_code)]

use amo_hardware::access::AccessPolicy;
use amo_hardware::engine::HardwareEngine;
use amo_hardware::fs::FsRoots;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A temporary mock root laid out as `proc/`, `sys/`, `dev/`, `etc/`, `run/`.
pub struct Fixture {
    root: tempfile::TempDir,
}

impl Fixture {
    /// Create an empty fixture.
    pub fn new() -> Self {
        let root = tempfile::tempdir().expect("tempdir");
        set_mode(root.path(), 0o755);
        for dir in ["proc", "sys", "dev", "etc", "run"] {
            let p = root.path().join(dir);
            std::fs::create_dir_all(&p).expect("create root dir");
            set_mode(&p, 0o755);
        }
        Fixture { root }
    }

    /// Fixture base directory.
    pub fn base(&self) -> &Path {
        self.root.path()
    }

    /// Absolute path of a fixture entry.
    pub fn path(&self, rel: impl AsRef<Path>) -> PathBuf {
        self.root.path().join(rel)
    }

    /// Create a directory (and parents), world traversable.
    pub fn dir(&self, rel: impl AsRef<Path>) -> &Self {
        let path = self.path(rel);
        create_world_dirs(self.base(), &path);
        self
    }

    /// Create a world-readable file (mode 0644).
    pub fn file(&self, rel: impl AsRef<Path>, content: impl AsRef<[u8]>) -> &Self {
        let path = self.path(rel);
        if let Some(parent) = path.parent() {
            create_world_dirs(self.base(), parent);
        }
        std::fs::write(&path, content).expect("write fixture file");
        set_mode(&path, 0o644);
        self
    }

    /// Create a root-only file (mode 0600).
    pub fn private_file(&self, rel: impl AsRef<Path>, content: impl AsRef<[u8]>) -> &Self {
        let path = self.path(rel);
        if let Some(parent) = path.parent() {
            create_world_dirs(self.base(), parent);
        }
        std::fs::write(&path, content).expect("write fixture file");
        set_mode(&path, 0o600);
        self
    }

    /// Create a symlink at `rel` pointing to `target`.
    pub fn symlink(&self, rel: impl AsRef<Path>, target: impl AsRef<Path>) -> &Self {
        let path = self.path(rel);
        if let Some(parent) = path.parent() {
            create_world_dirs(self.base(), parent);
        }
        std::os::unix::fs::symlink(target, &path).expect("symlink");
        self
    }

    /// Engine with elevated read-only access (fixture files are owned by root).
    pub fn engine(&self) -> HardwareEngine {
        HardwareEngine::builder()
            .roots(FsRoots::under(self.base()))
            .access_policy(AccessPolicy::elevated_read_only())
            .inventory_ttl(None)
            .build()
    }

    /// Engine with normal user mode (root-only files are permission denied).
    pub fn engine_normal(&self) -> HardwareEngine {
        HardwareEngine::builder()
            .roots(FsRoots::under(self.base()))
            .access_policy(AccessPolicy::normal())
            .inventory_ttl(None)
            .build()
    }

    /// Engine with a very short inventory TTL.
    pub fn engine_ttl(&self, ttl: Duration) -> HardwareEngine {
        HardwareEngine::builder()
            .roots(FsRoots::under(self.base()))
            .access_policy(AccessPolicy::elevated_read_only())
            .inventory_ttl(Some(ttl))
            .build()
    }
}

impl Default for Fixture {
    fn default() -> Self {
        Self::new()
    }
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

fn create_world_dirs(base: &Path, path: &Path) {
    std::fs::create_dir_all(path).expect("create dir");
    // The process umask may be 077; make the tree traversable so normal-mode
    // tests behave like a real system.
    let mut cur = Some(path);
    while let Some(p) = cur {
        set_mode(p, 0o755);
        if p == base {
            break;
        }
        cur = p.parent();
    }
    set_mode(base, 0o755);
}

/// Content fingerprint of a tree: (relative path, mode bits, content hash).
pub fn tree_fingerprint(root: &Path) -> Vec<(String, u32, u64)> {
    use std::os::unix::fs::PermissionsExt;
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .display()
                .to_string();
            let mode = meta.permissions().mode() & 0o7777;
            if meta.is_dir() {
                stack.push(path);
                out.push((rel, mode, 0));
            } else if meta.is_file() {
                let content = std::fs::read(&path).unwrap_or_default();
                let mut hasher = DefaultHasher::new();
                content.hash(&mut hasher);
                out.push((rel, mode, hasher.finish()));
            } else {
                out.push((rel, mode, 1));
            }
        }
    }
    out.sort();
    out
}

/// Build a raw SMBIOS table with BIOS, system, baseboard, processor, cache,
/// memory array and two DIMMs.
pub fn smbios_table() -> Vec<u8> {
    let mut out = Vec::new();

    // Type 0: BIOS
    let mut s = header(0, 0x18);
    s[0x04] = 1;
    s[0x05] = 2;
    s[0x08] = 3;
    out.extend_from_slice(&s);
    out.extend_from_slice(b"American Megatrends Inc.\0");
    out.extend_from_slice(b"1.2.3\0");
    out.extend_from_slice(b"03/14/2024\0");
    out.push(0);

    // Type 1: System
    let mut s = header(1, 0x1B);
    s[0x04] = 1;
    s[0x05] = 2;
    s[0x06] = 3;
    s[0x07] = 4;
    out.extend_from_slice(&s);
    out.extend_from_slice(b"ASUSTeK COMPUTER INC.\0");
    out.extend_from_slice(b"ROG STRIX B550-F GAMING\0");
    out.extend_from_slice(b"1.0\0");
    out.extend_from_slice(b"SYSTEM-SERIAL\0");
    out.push(0);

    // Type 4: Processor
    let mut s = header(4, 0x30);
    s[0x04] = 1;
    s[0x07] = 2;
    s[0x10] = 3;
    s[0x14..0x16].copy_from_slice(&4600u16.to_le_bytes());
    s[0x16..0x18].copy_from_slice(&3800u16.to_le_bytes());
    s[0x23..0x25].copy_from_slice(&8u16.to_le_bytes());
    s[0x25..0x27].copy_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&s);
    out.extend_from_slice(b"AM4 Socket\0");
    out.extend_from_slice(b"Advanced Micro Devices, Inc.\0");
    out.extend_from_slice(b"Ryzen 7 5800X 8-Core Processor\0");
    out.push(0);

    // Type 16: Physical Memory Array
    let mut s = header(16, 0x17);
    s[0x06] = 3; // no error correction
    s[0x0D..0x0F].copy_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&s);
    out.push(0);

    // Type 17: two DIMMs
    for (locator, manufacturer, part, size_mb, speed) in [
        (
            "DIMM_A1",
            "Corsair",
            "CMK32GX4M2B3200C16",
            16384u16,
            3200u16,
        ),
        (
            "DIMM_B1",
            "Corsair",
            "CMK32GX4M2B3200C16",
            16384u16,
            3200u16,
        ),
    ] {
        let mut s = header(17, 0x28);
        s[0x0C..0x0E].copy_from_slice(&size_mb.to_le_bytes());
        s[0x0E] = 0x09; // DIMM
        s[0x10] = 1; // locator
        s[0x11] = 2; // bank
        s[0x12] = 0x1A; // DDR4
        s[0x15..0x17].copy_from_slice(&speed.to_le_bytes());
        s[0x17] = 3; // manufacturer
        s[0x18] = 4; // serial
        s[0x1A] = 5; // part number
        s[0x1B] = 1; // single rank
        s[0x20..0x22].copy_from_slice(&speed.to_le_bytes());
        s[0x26..0x28].copy_from_slice(&1200u16.to_le_bytes()); // 1.2 V
        out.extend_from_slice(&s);
        out.extend_from_slice(format!("{locator}\0").as_bytes());
        out.extend_from_slice(b"BANK 0\0");
        out.extend_from_slice(format!("{manufacturer}\0").as_bytes());
        out.extend_from_slice(b"SN-1234\0");
        out.extend_from_slice(format!("{part}\0").as_bytes());
        out.push(0);
    }

    // End of table
    out.extend_from_slice(&[127, 4, 0, 0]);
    out
}

fn header(kind: u8, len: u8) -> Vec<u8> {
    let mut v = vec![kind, len, 0, 0];
    v.resize(len as usize, 0);
    v
}

/// SMBIOS entry point carrying a version (only offsets 7/8 are read).
pub fn smbios_entry_point(major: u8, minor: u8) -> Vec<u8> {
    let mut v = vec![0u8; 0x20];
    v[0..5].copy_from_slice(b"_SM3_");
    v[7] = major;
    v[8] = minor;
    v
}

/// A valid 128-byte EDID base block for a Dell 1920x1080 panel.
pub fn edid_block() -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[..8].copy_from_slice(&[0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00]);
    b[8] = 0x10; // "DEL"
    b[9] = 0xAC;
    b[10] = 0x34;
    b[11] = 0x12;
    b[16] = 12;
    b[17] = 30; // year 2020
    b[18] = 1;
    b[19] = 3;
    b[20] = 0x80; // digital
    b[21] = 52;
    b[22] = 32;
    // Preferred timing: 1920x1080 @ ~60 Hz
    let d = &mut b[54..72];
    d[0..2].copy_from_slice(&14850u16.to_le_bytes());
    d[2] = 0x80;
    d[3] = 0x18;
    d[4] = 0x71;
    d[5] = 0x38;
    d[6] = 0x2D;
    d[7] = 0x40;
    // Monitor name
    let n = &mut b[72..90];
    n[3] = 0xFC;
    for (i, c) in b"DELL U2419H".iter().enumerate() {
        n[5 + i] = *c;
    }
    n[16] = 0x0A;
    b
}

/// Write a standard `/proc/stat`-style file body.
pub fn proc_stat(cpus: usize) -> String {
    let mut out = String::new();
    let line = |id: Option<usize>, user: u64| {
        let prefix = match id {
            Some(id) => format!("cpu{id}"),
            None => "cpu".to_string(),
        };
        format!("{prefix} {user} 0 100 800 50 0 0 0 0 0\n")
    };
    out.push_str(&line(None, (100 * cpus) as u64));
    for i in 0..cpus {
        out.push_str(&line(Some(i), 100));
    }
    out.push_str("intr 12345 0 0\nctxt 999\nbtime 1700000000\nprocs_running 2\nprocs_blocked 1\n");
    out
}

/// Write a `/proc/meminfo` body for a machine with `total_mib` RAM.
pub fn proc_meminfo(total_mib: u64) -> String {
    let total_kb = total_mib * 1024;
    format!(
        "MemTotal:       {total_kb} kB\nMemFree:        {} kB\nMemAvailable:   {} kB\nBuffers:        1024 kB\nCached:         65536 kB\nSwapCached:     0 kB\nSwapTotal:      2097152 kB\nSwapFree:       1048576 kB\nShmem:          2048 kB\nSlab:           8192 kB\nDirty:          4 kB\nCommitted_AS:   1048576 kB\n",
        total_kb / 4,
        total_kb / 2
    )
}

/// A `/proc/net/dev` body with one Ethernet interface.
pub fn proc_net_dev() -> String {
    "Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo:     500       5    0    0    0     0          0         0      500       5    0    0    0     0       0          0
  eth0: 1000000    1000    2    1    0     0          0         0   500000     800    3    4    0     0       0          0
"
    .to_string()
}

/// A `/proc/diskstats` body is not needed by tests; sysfs `stat` files are
/// used instead.
pub fn block_stat() -> String {
    // read_ios read_merges read_sectors read_ticks write_ios write_merges
    // write_sectors write_ticks in_flight io_ticks time_in_queue
    "100 0 204800 500 50 0 102400 250 0 300 1200\n".to_string()
}
