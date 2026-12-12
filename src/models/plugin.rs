//! Records produced by plugins.

use crate::models::metric::Metric;
use std::collections::BTreeMap;

/// A plugin-provided inventory or telemetry record.
///
/// Plugins are intentionally decoupled from the internal collector types: they
/// produce generic named records with attributes and metrics, which are
/// embedded verbatim in the inventory/snapshot records.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginRecord {
    /// Plugin name.
    pub plugin: String,
    /// Plugin version.
    pub version: String,
    /// Category (`gpu`, `sensor`, `storage`, ...).
    pub category: String,
    /// Record name.
    pub name: String,
    /// Free-form string attributes.
    pub attributes: BTreeMap<String, String>,
    /// Numeric metrics.
    pub metrics: Vec<PluginMetric>,
}

/// A named metric inside a plugin record.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginMetric {
    /// Metric name.
    pub name: String,
    /// Metric value with provenance.
    pub metric: Metric<f64>,
}
