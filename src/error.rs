//! Error types for the amo-hardware engine.
//!
//! The engine is designed so that a failing hardware backend never aborts a
//! whole scan: most collectors record per-metric availability instead of
//! returning an error. These types cover the failures that are truly fatal to
//! an operation (bad configuration, serialization, plugin failure, ...).

use std::path::PathBuf;

/// Fatal engine error.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// An I/O error that prevented an operation from completing.
    #[error("I/O error at {path}: {source}")]
    Io {
        /// Path involved in the failed operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },

    /// Invalid engine configuration.
    #[error("invalid configuration: {0}")]
    Config(String),

    /// An external command was rejected by the allowlist or policy.
    #[error("external command `{tool}` denied: {reason}")]
    ExternalCommandDenied {
        /// Tool name.
        tool: String,
        /// Why it was denied.
        reason: String,
    },

    /// An external command failed.
    #[error("external command `{tool}` failed: {reason}")]
    ExternalCommandFailed {
        /// Tool name.
        tool: String,
        /// Failure detail.
        reason: String,
    },

    /// JSON (de)serialization failed.
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// A plugin returned an error.
    #[error("plugin `{plugin}` failed: {message}")]
    Plugin {
        /// Plugin name.
        plugin: String,
        /// Error message.
        message: String,
    },

    /// The monitor was stopped or its worker disappeared.
    #[error("monitor is no longer running")]
    MonitorStopped,

    /// The engine has no data because discovery has not run yet.
    #[error("no inventory available; call discover() first")]
    NoInventory,
}

/// Convenience result type used across the crate.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Build an [`Error::Io`] from a path and an I/O error.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }
}
