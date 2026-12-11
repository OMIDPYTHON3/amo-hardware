//! Discovery benchmark (no external benchmarking framework, so it runs on a
//! Raspberry Pi without extra dependencies).
//!
//! Run with: `cargo bench`

use amo_hardware::HardwareEngine;
use std::time::Instant;

fn main() {
    let engine = HardwareEngine::new();
    // Warm up caches and the name databases.
    let _ = engine.discover();

    let iterations = 20;
    let mut inventory_total = 0.0;
    let mut snapshot_total = 0.0;
    for _ in 0..iterations {
        engine.invalidate_cache();
        let start = Instant::now();
        let inventory = engine.discover().expect("discover");
        inventory_total += start.elapsed().as_secs_f64();
        std::hint::black_box(&inventory);

        let start = Instant::now();
        let snapshot = engine.collect().expect("collect");
        snapshot_total += start.elapsed().as_secs_f64();
        std::hint::black_box(&snapshot);
    }
    println!(
        "discovery: {:.2} ms/iter",
        inventory_total / iterations as f64 * 1000.0
    );
    println!(
        "snapshot:  {:.2} ms/iter",
        snapshot_total / iterations as f64 * 1000.0
    );
    println!("note: results depend on the host and on which kernel interfaces are readable");
}
