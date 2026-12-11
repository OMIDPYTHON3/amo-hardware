//! Records produced by plugins.

use crate::models::metric::Metric;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A plugin-provided inventory or telemetry record.
///
/// Plugins are intentionally decoupled from the internal collector types: they
/// produce generic named records with attributes and metrics, which are
/// embedded verbatim in the inventory/snapshot JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, String>,
    /// Numeric metrics.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub metrics: Vec<PluginMetric>,
}

/// A named metric inside a plugin record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginMetric {
    /// Metric name.
    pub name: String,
    /// Metric value with provenance.
    pub metric: Metric<f64>,
}
