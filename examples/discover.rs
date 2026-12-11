//! Discover the hardware inventory and print it as JSON.
//!
//! Run with: `cargo run --example discover`

use amo_hardware::HardwareEngine;

fn main() -> amo_hardware::Result<()> {
    let engine = HardwareEngine::new();
    let inventory = engine.discover()?;
    println!("{}", serde_json::to_string_pretty(&inventory)?);
    Ok(())
}
