//! JSON serialization with a versioned schema.
//!
//! Every document already carries a `schema_version` field
//! (`amo-hardware/inventory/v1`, `amo-hardware/snapshot/v1`). These helpers add
//! ergonomic conversions for whole documents and individual categories.

use crate::error::Result;
use serde::{Deserialize, Serialize};

/// Overall schema family version.
pub const SCHEMA_VERSION: &str = "amo-hardware/v1";

/// Serialize any model to compact JSON.
pub fn to_json<T: Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string(value)?)
}

/// Serialize any model to pretty JSON.
pub fn to_json_pretty<T: Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)?)
}

/// Convert a model to a JSON value.
pub fn to_value<T: Serialize>(value: &T) -> Result<serde_json::Value> {
    Ok(serde_json::to_value(value)?)
}

/// Parse a model from JSON.
pub fn from_json<T: for<'de> Deserialize<'de>>(json: &str) -> Result<T> {
    Ok(serde_json::from_str(json)?)
}

/// A minimal error document for JSON APIs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorDocument {
    /// Schema version.
    pub schema_version: String,
    /// Stable error kind.
    pub kind: String,
    /// Human readable message.
    pub message: String,
}

impl ErrorDocument {
    /// Build an error document from any error.
    pub fn new(err: &crate::Error) -> Self {
        let kind = match err {
            crate::Error::Io { .. } => "io",
            crate::Error::Config(_) => "config",
            crate::Error::ExternalCommandDenied { .. } => "external_command_denied",
            crate::Error::ExternalCommandFailed { .. } => "external_command_failed",
            crate::Error::Serialization(_) => "serialization",
            crate::Error::Plugin { .. } => "plugin",
            crate::Error::MonitorStopped => "monitor_stopped",
            crate::Error::NoInventory => "no_inventory",
        };
        ErrorDocument {
            schema_version: SCHEMA_VERSION.to_string(),
            kind: kind.to_string(),
            message: err.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::metric::{Metric, Source, Unit};

    #[test]
    fn roundtrip_metric() {
        let m = Metric::supported(42u64, Unit::Count, Source::sysfs("/sys/x"));
        let json = to_json(&m).unwrap();
        let back: Metric<u64> = from_json(&json).unwrap();
        assert_eq!(m, back);
    }

    #[test]
    fn pretty_output() {
        let m = Metric::supported(1.5f64, Unit::Celsius, Source::derived("test"));
        let json = to_json_pretty(&m).unwrap();
        assert!(json.contains('\n'));
        assert!(json.contains("celsius"));
    }

    #[test]
    fn error_document() {
        let err = crate::Error::Config("bad".into());
        let doc = ErrorDocument::new(&err);
        assert_eq!(doc.kind, "config");
        assert!(doc.message.contains("bad"));
    }
}
