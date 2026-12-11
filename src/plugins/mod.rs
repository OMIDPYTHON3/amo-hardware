//! Plugin architecture for extending hardware coverage.
//!
//! Plugins are decoupled from the internal collectors: they receive a
//! [`PluginContext`] exposing only read-only filesystem access and return
//! generic [`PluginRecord`]s, which are embedded in the inventory/snapshot
//! JSON. Plugins can add new GPU vendors, CPU architectures, sensors, storage
//! controllers or vendor telemetry without touching the core.

use crate::fs::ReadOnlyRoot;
use crate::models::inventory::BackendError;
use crate::models::plugin::PluginRecord;
use crate::util::time::Timestamp;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

/// Error returned by a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginError {
    /// Human readable message.
    pub message: String,
}

impl PluginError {
    /// Build a plugin error.
    pub fn new(message: impl Into<String>) -> Self {
        PluginError {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PluginError {}

/// What a plugin can contribute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginCapability {
    /// Category (`gpu`, `cpu`, `sensor`, ...).
    pub category: String,
    /// Metric or record names.
    pub items: Vec<String>,
}

/// Read-only context handed to plugins.
pub struct PluginContext<'a> {
    fs: &'a ReadOnlyRoot,
    timestamp: Timestamp,
}

impl<'a> PluginContext<'a> {
    /// Build a context.
    pub fn new(fs: &'a ReadOnlyRoot, timestamp: Timestamp) -> Self {
        PluginContext { fs, timestamp }
    }

    /// Read-only filesystem view.
    pub fn fs(&self) -> &ReadOnlyRoot {
        self.fs
    }

    /// Collection timestamp.
    pub fn timestamp(&self) -> Timestamp {
        self.timestamp
    }
}

/// A hardware detection plugin.
///
/// Implementations must be `Send + Sync` because the engine can be shared
/// across threads (e.g. by a monitor).
pub trait HardwarePlugin: Send + Sync {
    /// Unique plugin name.
    fn name(&self) -> &str;

    /// Plugin version.
    fn version(&self) -> &str {
        "0.1.0"
    }

    /// Declared capabilities.
    fn capabilities(&self) -> Vec<PluginCapability> {
        Vec::new()
    }

    /// Contribute static inventory records.
    fn inventory(&self, _ctx: &PluginContext<'_>) -> Result<Vec<PluginRecord>, PluginError> {
        Ok(Vec::new())
    }

    /// Contribute live telemetry records.
    fn telemetry(&self, _ctx: &PluginContext<'_>) -> Result<Vec<PluginRecord>, PluginError> {
        Ok(Vec::new())
    }
}

/// Registry of plugins attached to an engine.
#[derive(Default)]
pub struct PluginRegistry {
    plugins: Vec<Arc<dyn HardwarePlugin>>,
}

impl PluginRegistry {
    /// Empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a plugin (replacing one with the same name).
    pub fn register(&mut self, plugin: Arc<dyn HardwarePlugin>) {
        self.plugins.retain(|p| p.name() != plugin.name());
        self.plugins.push(plugin);
    }

    /// Registered plugin names.
    pub fn names(&self) -> Vec<String> {
        self.plugins.iter().map(|p| p.name().to_string()).collect()
    }

    /// Number of plugins.
    pub fn len(&self) -> usize {
        self.plugins.len()
    }

    /// Whether no plugin is registered.
    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }

    /// Run all inventory hooks, isolating failures per plugin.
    pub fn run_inventory(
        &self,
        fs: &ReadOnlyRoot,
        timestamp: Timestamp,
    ) -> (Vec<PluginRecord>, Vec<BackendError>) {
        let ctx = PluginContext::new(fs, timestamp);
        let mut records = Vec::new();
        let mut errors = Vec::new();
        for plugin in &self.plugins {
            match plugin.inventory(&ctx) {
                Ok(mut r) => records.append(&mut r),
                Err(e) => errors.push(BackendError::new(
                    plugin.name(),
                    "plugin",
                    e.message,
                    crate::models::metric::Availability::Error,
                )),
            }
        }
        (records, errors)
    }

    /// Run all telemetry hooks, isolating failures per plugin.
    pub fn run_telemetry(
        &self,
        fs: &ReadOnlyRoot,
        timestamp: Timestamp,
    ) -> (Vec<PluginRecord>, Vec<BackendError>) {
        let ctx = PluginContext::new(fs, timestamp);
        let mut records = Vec::new();
        let mut errors = Vec::new();
        for plugin in &self.plugins {
            match plugin.telemetry(&ctx) {
                Ok(mut r) => records.append(&mut r),
                Err(e) => errors.push(BackendError::new(
                    plugin.name(),
                    "plugin",
                    e.message,
                    crate::models::metric::Availability::Error,
                )),
            }
        }
        (records, errors)
    }
}

/// Shared, thread-safe plugin registry handle.
pub type SharedPluginRegistry = Arc<RwLock<PluginRegistry>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::AccessPolicy;
    use crate::models::metric::{Metric, Source, Unit};
    use crate::models::plugin::PluginMetric;

    struct DemoPlugin;

    impl HardwarePlugin for DemoPlugin {
        fn name(&self) -> &str {
            "demo"
        }
        fn inventory(&self, _ctx: &PluginContext<'_>) -> Result<Vec<PluginRecord>, PluginError> {
            Ok(vec![PluginRecord {
                plugin: "demo".into(),
                version: "1.0".into(),
                category: "sensor".into(),
                name: "demo-sensor".into(),
                attributes: Default::default(),
                metrics: vec![PluginMetric {
                    name: "value".into(),
                    metric: Metric::supported(1.0, Unit::Percent, Source::derived("demo")),
                }],
            }])
        }
    }

    struct FailingPlugin;

    impl HardwarePlugin for FailingPlugin {
        fn name(&self) -> &str {
            "failing"
        }
        fn inventory(&self, _ctx: &PluginContext<'_>) -> Result<Vec<PluginRecord>, PluginError> {
            Err(PluginError::new("boom"))
        }
    }

    #[test]
    fn registry_isolates_failures() {
        let mut reg = PluginRegistry::new();
        reg.register(Arc::new(DemoPlugin));
        reg.register(Arc::new(FailingPlugin));
        assert_eq!(reg.len(), 2);
        let fs = ReadOnlyRoot::new(AccessPolicy::normal());
        let (records, errors) = reg.run_inventory(&fs, Timestamp::from_unix_ms(0));
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].plugin, "demo");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].backend, "failing");
    }

    #[test]
    fn duplicate_names_replace() {
        let mut reg = PluginRegistry::new();
        reg.register(Arc::new(DemoPlugin));
        reg.register(Arc::new(DemoPlugin));
        assert_eq!(reg.len(), 1);
    }
}
