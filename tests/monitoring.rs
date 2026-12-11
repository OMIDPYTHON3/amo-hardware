//! Continuous monitoring: snapshots are delivered at the configured interval,
//! rates become available on the second sample, and the monitor stops cleanly.

mod common;

use amo_hardware::models::metric::Availability;
use common::{proc_meminfo, proc_stat, Fixture};
use std::time::Duration;

fn fixture() -> Fixture {
    let f = Fixture::new();
    f.file(
        "proc/cpuinfo",
        "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Test\n",
    );
    f.file("proc/stat", proc_stat(2));
    f.file("proc/meminfo", proc_meminfo(2048));
    f.file("proc/mounts", "/dev/sda1 / ext4 rw 0 0\n");
    f.file("proc/uptime", "100 90\n");
    f.file("sys/devices/system/cpu/online", "0-1\n");
    f.file("sys/class/net/eth0/statistics/rx_bytes", "1000");
    f.file("sys/class/net/eth0/statistics/tx_bytes", "500");
    f.file("sys/class/net/eth0/statistics/rx_packets", "10");
    f.file("sys/class/net/eth0/statistics/tx_packets", "5");
    f.file("sys/block/sda/stat", "10 0 80 5 10 0 80 5 0 10 10\n");
    f.file("sys/block/sda/size", "2048");
    f
}

#[test]
fn monitor_streams_snapshots() {
    let f = fixture();
    let engine = f.engine();
    let mut monitor = engine.monitor(Duration::from_millis(40));
    assert!(monitor.is_running());

    let first = monitor
        .recv_timeout(Duration::from_secs(15))
        .expect("first snapshot");
    let second = monitor
        .recv_timeout(Duration::from_secs(15))
        .expect("second snapshot");
    let third = monitor
        .recv_timeout(Duration::from_secs(15))
        .expect("third snapshot");

    assert!(second.captured_at.unix_ms >= first.captured_at.unix_ms);
    assert!(third.captured_at.unix_ms >= second.captured_at.unix_ms);

    // On the first sample there is no previous counter state; afterwards the
    // derived rates are available (and are a real 0 for the static fixture).
    let eth0 = |s: &amo_hardware::models::telemetry::Snapshot| {
        s.network
            .iter()
            .find(|n| n.name == "eth0")
            .cloned()
            .unwrap()
    };
    assert_eq!(
        eth0(&first).download_rate.availability,
        Availability::Unavailable
    );
    assert_eq!(
        eth0(&second).download_rate.availability,
        Availability::Supported
    );
    assert_eq!(eth0(&second).download_rate.value, Some(0.0));
    assert_eq!(
        eth0(&third).download_rate.availability,
        Availability::Supported
    );

    monitor.stop();
    assert!(!monitor.is_running());
}

#[test]
fn dropping_the_monitor_stops_the_worker() {
    let f = fixture();
    let engine = f.engine();
    {
        let monitor = engine.monitor(Duration::from_millis(20));
        let _ = monitor.recv_timeout(Duration::from_secs(15));
    }
    // The drop path joins the worker; reaching this point without a hang is
    // the check.
}

#[test]
fn monitor_interval_is_clamped() {
    let cfg = amo_hardware::engine::MonitorConfig::new(Duration::ZERO);
    assert_eq!(cfg.interval, Duration::from_millis(10));
}
