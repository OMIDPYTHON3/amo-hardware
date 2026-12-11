//! Read-only security checks.
//!
//! These are executable guarantees, not just documentation:
//! - no write-capable filesystem/process API appears in production code,
//! - the only raw device open uses `O_RDONLY`,
//! - no shell is ever spawned,
//! - a full discovery + telemetry pass leaves the mocked filesystem untouched.

mod common;

use common::{proc_meminfo, proc_stat, Fixture};
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Source code with the unit-test modules stripped (tests are allowed to
/// create fixtures; production code is not).
fn production_source(path: &Path) -> String {
    let content = std::fs::read_to_string(path).unwrap();
    match content.find("#[cfg(test)]") {
        Some(i) => content[..i].to_string(),
        None => content,
    }
}

#[test]
fn no_write_apis_in_production_code() {
    let forbidden = [
        "std::fs::write",
        "fs::write(",
        "File::create",
        "OpenOptions",
        "remove_file",
        "remove_dir",
        "remove_dir_all",
        "rename(",
        "set_permissions",
        "create_dir",
        "hard_link",
        "symlink(",
        "copy(",
        "write_all(",
        "libc::write",
        "libc::pwrite",
        "libc::unlink",
        "libc::rename",
        "libc::mkdir",
        "libc::chmod",
        "libc::mount",
        "libc::init_module",
        "libc::finit_module",
        "libc::delete_module",
        "libc::setuid",
        "libc::setgid",
        "libc::seteuid",
    ];
    for file in rust_files(Path::new("src")) {
        let src = production_source(&file);
        for pattern in forbidden {
            assert!(
                !src.contains(pattern),
                "{} contains forbidden write/privilege API `{pattern}`",
                file.display()
            );
        }
    }
}

#[test]
fn device_access_is_read_only() {
    let src = production_source(Path::new("src/nvme.rs"));
    assert!(
        src.contains("O_RDONLY"),
        "NVMe access must open the device read-only"
    );
    for flag in ["O_WRONLY", "O_RDWR", "O_CREAT", "O_TRUNC", "O_APPEND"] {
        assert!(!src.contains(flag), "NVMe access must not use {flag}");
    }
    // Exactly one admin command, and it is Get Log Page.
    assert_eq!(src.matches("opcode: NVME_ADMIN_GET_LOG_PAGE").count(), 1);
    assert_eq!(src.matches("opcode: 0x").count(), 0);
    assert_eq!(src.matches("NVME_ADMIN_GET_LOG_PAGE").count(), 2); // constant + use
}

#[test]
fn no_shell_execution() {
    for file in rust_files(Path::new("src")) {
        let src = production_source(&file);
        for pattern in [
            "Command::new(\"sh\"",
            "Command::new(\"bash\"",
            "Command::new(\"/bin/sh\"",
            "Command::new(\"/bin/bash\"",
            "\"-c\"",
            "| sh",
            "| bash",
        ] {
            assert!(
                !src.contains(pattern),
                "{} contains shell invocation pattern `{pattern}`",
                file.display()
            );
        }
        if src.contains("Command::new") {
            assert_eq!(
                file,
                Path::new("src/exec.rs"),
                "external commands must only be spawned by the guarded runner"
            );
        }
    }
}

#[test]
fn no_unexpected_ioctls() {
    for file in rust_files(Path::new("src")) {
        if file.ends_with("nvme.rs") {
            continue;
        }
        let src = production_source(&file);
        assert!(
            !src.contains("libc::ioctl"),
            "{} must not call ioctl directly",
            file.display()
        );
    }
    // The single audited ioctl lives in nvme.rs with a documented read-only command.
    let nvme = production_source(Path::new("src/nvme.rs"));
    assert_eq!(nvme.matches("libc::ioctl").count(), 1);
}

#[test]
fn full_scan_leaves_the_tree_untouched() {
    let f = Fixture::new();
    f.file(
        "proc/cpuinfo",
        "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Test\n",
    );
    f.file("proc/stat", proc_stat(1));
    f.file("proc/meminfo", proc_meminfo(2048));
    f.file("proc/mounts", "/dev/sda1 / ext4 rw 0 0\n");
    f.file("proc/uptime", "10.0 9.0\n");
    f.file("sys/class/hwmon/hwmon0/name", "coretemp");
    f.file("sys/class/hwmon/hwmon0/temp1_input", "40000");
    f.file("sys/block/sda/size", "2048");
    f.file("sys/block/sda/stat", "1 0 8 1 1 0 8 1 0 1 1\n");
    f.file("sys/class/net/eth0/statistics/rx_bytes", "10");
    f.file("sys/class/net/eth0/statistics/tx_bytes", "20");
    f.private_file("sys/firmware/dmi/tables/DMI", b"\x7f\x04\x00\x00");

    let before = common::tree_fingerprint(f.base());
    let engine = f.engine();
    for _ in 0..3 {
        engine.discover().unwrap();
        engine.collect().unwrap();
    }
    let after = common::tree_fingerprint(f.base());
    assert_eq!(before, after, "no discovery pass may modify the filesystem");
}

#[test]
fn access_policy_is_read_only_by_construction() {
    // The policy exposes only read toggles; there is no writable() accessor.
    let policy = amo_hardware::access::AccessPolicy::normal();
    assert!(!policy.allow_elevated_readonly);
    assert!(!policy.allow_external_commands);
    assert!(!policy.allow_network_probe);
    let elevated = amo_hardware::access::AccessPolicy::elevated_read_only();
    assert!(elevated.allow_elevated_readonly);
    // Elevated mode only affects reads, never commands.
    assert!(!elevated.allow_external_commands);
}
