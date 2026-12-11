//! Permission handling: root-only files under normal mode must be reported as
//! `permission_denied`, never as zero or as "unsupported", and must become
//! readable in the explicit elevated read-only mode.

mod common;

use amo_hardware::models::metric::Availability;
use common::{proc_meminfo, proc_stat, smbios_entry_point, smbios_table, Fixture};

fn build_restricted() -> Fixture {
    let f = Fixture::new();
    f.file("etc/os-release", "ID=test\n");
    f.file(
        "proc/cpuinfo",
        "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Test CPU\nflags\t\t: fpu sse\n",
    );
    f.file("proc/stat", proc_stat(1));
    f.file("proc/uptime", "100.0 90.0\n");
    f.file("proc/mounts", "/dev/sda1 / ext4 rw 0 0\n");
    // Root-only files: readable only by root (the tests may run as root, and
    // normal mode must still refuse them).
    f.private_file("proc/meminfo", proc_meminfo(8192));
    f.dir("sys/class/hwmon/hwmon0");
    f.file("sys/class/hwmon/hwmon0/name", "coretemp");
    f.private_file("sys/class/hwmon/hwmon0/temp1_input", "42000");
    f.file("sys/class/hwmon/hwmon0/temp1_label", "Package id 0");
    f.private_file("sys/firmware/dmi/tables/DMI", smbios_table());
    f.file(
        "sys/firmware/dmi/tables/smbios_entry_point",
        smbios_entry_point(3, 4),
    );
    f
}

#[test]
fn normal_mode_reports_permission_denied() {
    let f = build_restricted();
    let engine = f.engine_normal();
    let inventory = engine.discover().unwrap();

    // /proc/meminfo is root-only: the total is permission denied, not 0.
    assert_eq!(
        inventory.memory.total.availability,
        Availability::PermissionDenied
    );
    assert_eq!(inventory.memory.total.value, None);

    // hwmon input is root-only: the sensor exists but its value is denied.
    assert_eq!(inventory.sensors.hwmon.len(), 1);
    let snapshot = engine.collect().unwrap();
    let temp = snapshot
        .sensors
        .iter()
        .find(|s| s.chip == "coretemp")
        .unwrap();
    assert_eq!(temp.value.availability, Availability::PermissionDenied);
    assert_eq!(temp.value.value, None);
    assert_eq!(
        temp.value.permission,
        amo_hardware::models::metric::Permission::Elevated
    );

    // The raw SMBIOS table is root-only: DIMM details are not available.
    assert!(inventory.motherboard.smbios.is_none());

    // Interfaces that simply do not exist are reported as absent, and the
    // corresponding hardware lists stay empty instead of inventing devices.
    assert!(inventory.power.supplies.is_empty());
    assert!(inventory.gpus.is_empty());
    assert!(inventory.storage.devices.is_empty());

    // A missing cpufreq file is unsupported, not zero.
    assert_eq!(
        inventory.cpu.max_freq.availability,
        Availability::Unsupported
    );
    assert_eq!(inventory.cpu.max_freq.value, None);
}

#[test]
fn elevated_mode_reads_the_same_files() {
    let f = build_restricted();
    let engine = f.engine();
    let inventory = engine.discover().unwrap();
    assert_eq!(inventory.memory.total.availability, Availability::Supported);
    assert_eq!(inventory.memory.total.value, Some(8192 * 1024 * 1024));
    assert_eq!(inventory.memory.modules.len(), 2);
    assert!(inventory.motherboard.smbios.is_some());

    let snapshot = engine.collect().unwrap();
    let temp = snapshot
        .sensors
        .iter()
        .find(|s| s.chip == "coretemp")
        .unwrap();
    assert_eq!(temp.value.availability, Availability::Supported);
    assert_eq!(temp.value.value, Some(42.0));
}

#[test]
fn capabilities_report_permission_state() {
    let f = build_restricted();
    let caps = f.engine_normal().capabilities();
    assert_eq!(caps.elevated, amo_hardware::syscall::effective_uid() == 0);
    assert!(!caps.elevated_reads_allowed);
    assert!(caps.has("proc.cpuinfo"));
    // Root-only files are reported as permission denied under normal mode.
    assert_eq!(
        caps.interface("proc.meminfo"),
        amo_hardware::models::system::InterfaceStatus::PermissionDenied
    );
    // The DMI tables directory is listable; the individual table files are
    // root-only, which the collector handles per file.
    assert!(caps.has("sys.dmi.tables"));

    let elevated = f.engine().capabilities();
    assert!(elevated.elevated_reads_allowed);
    assert!(elevated.has("proc.meminfo"));
}
