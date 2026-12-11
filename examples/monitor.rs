//! Monitor live telemetry for a few samples and print a compact summary.
//!
//! Run with: `cargo run --example monitor`

use amo_hardware::HardwareEngine;
use std::time::Duration;

fn main() -> amo_hardware::Result<()> {
    let engine = HardwareEngine::new();
    let monitor = engine.monitor(Duration::from_millis(500));

    for sample in 0..5 {
        let snapshot = monitor.recv()?;
        println!(
            "sample {sample}: cpu={:?}% cores={} mem={:?} MiB gpus={} sensors={} storage={} net={}",
            snapshot.cpu.usage.value.map(|v| v.round()),
            snapshot.cpu.cores.len(),
            snapshot.memory.used.value.map(|b| b / 1024 / 1024),
            snapshot.gpus.len(),
            snapshot.sensors.len(),
            snapshot.storage.len(),
            snapshot.network.len(),
        );
    }
    drop(monitor);
    Ok(())
}
