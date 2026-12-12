//! Register a custom plugin and show its records in the inventory.
//!
//! Run with: `cargo run --example custom_plugin`

use amo_hardware::models::metric::{Metric, Source, Unit};
use amo_hardware::models::plugin::{PluginMetric, PluginRecord};
use amo_hardware::plugins::{HardwarePlugin, PluginContext, PluginError};
use amo_hardware::HardwareEngine;
use std::sync::Arc;

/// A plugin that reports the kernel release as an inventory record.
struct KernelReleasePlugin;

impl HardwarePlugin for KernelReleasePlugin {
    fn name(&self) -> &str {
        "kernel-release"
    }

    fn version(&self) -> &str {
        "1.0.0"
    }

    fn inventory(&self, ctx: &PluginContext<'_>) -> Result<Vec<PluginRecord>, PluginError> {
        let release = ctx
            .fs()
            .read_trimmed(&ctx.fs().proc_path("sys/kernel/osrelease"))
            .unwrap_or_else(|| "unknown".to_string());
        Ok(vec![PluginRecord {
            plugin: self.name().to_string(),
            version: self.version().to_string(),
            category: "system".to_string(),
            name: "kernel-release".to_string(),
            attributes: [("release".to_string(), release.clone())]
                .into_iter()
                .collect(),
            metrics: vec![PluginMetric {
                name: "release-length".to_string(),
                metric: Metric::supported(
                    release.len() as f64,
                    Unit::Count,
                    Source::plugin(self.name(), "osrelease"),
                ),
            }],
        }])
    }
}

fn main() -> amo_hardware::Result<()> {
    let engine = HardwareEngine::builder()
        .plugin(Arc::new(KernelReleasePlugin))
        .build();
    let inventory = engine.discover()?;
    for record in &inventory.plugins {
        println!(
            "plugin {} v{} [{}] {}",
            record.plugin, record.version, record.category, record.name
        );
        for (key, value) in &record.attributes {
            println!("  {key} = {value}");
        }
        for metric in &record.metrics {
            println!(
                "  {} = {:?} {} ({})",
                metric.name,
                metric.metric.value,
                metric.metric.unit.as_str(),
                metric.metric.availability.as_str()
            );
        }
    }
    Ok(())
}
