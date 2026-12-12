//! Discover the hardware inventory through the native Rust API.
//!
//! Run with: `cargo run --example discover`

use amo_hardware::HardwareEngine;

fn main() -> amo_hardware::Result<()> {
    let engine = HardwareEngine::new();
    let inventory = engine.discover()?;

    println!(
        "system:  {} {} ({})",
        inventory.system.os_name.as_deref().unwrap_or("unknown"),
        inventory.system.os_version.as_deref().unwrap_or(""),
        inventory.system.architecture
    );
    println!(
        "cpu:     {} {} ({} cores / {} threads)",
        inventory.cpu.vendor.as_deref().unwrap_or("unknown"),
        inventory.cpu.model.as_deref().unwrap_or("unknown"),
        inventory
            .cpu
            .physical_cores
            .map(|v| v.to_string())
            .unwrap_or_else(|| "?".into()),
        inventory
            .cpu
            .logical_threads
            .map(|v| v.to_string())
            .unwrap_or_else(|| "?".into())
    );
    println!(
        "memory:  {} bytes",
        inventory.memory.total.value.unwrap_or(0)
    );
    for gpu in &inventory.gpus {
        println!(
            "gpu:     {} {} [{}]",
            gpu.vendor.as_str(),
            gpu.model.as_deref().unwrap_or("unknown"),
            gpu.backends.join(",")
        );
    }
    for dev in &inventory.storage.devices {
        println!(
            "storage: {} {} {} bytes",
            dev.name,
            dev.kind.as_str(),
            dev.capacity.value.unwrap_or(0)
        );
    }
    for iface in &inventory.network.interfaces {
        println!("network: {} {:?}", iface.name, iface.kind);
    }
    for chip in &inventory.sensors.hwmon {
        println!(
            "sensor:  hwmon{} {} ({} inputs)",
            chip.index,
            chip.name,
            chip.sensors.len()
        );
    }
    Ok(())
}
