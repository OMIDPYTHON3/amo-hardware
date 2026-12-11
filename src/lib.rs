//! # amo-hardware
//!
//! A professional, read-only Linux hardware detection and monitoring engine.
//!
//! The crate is a reusable library: applications build a [`HardwareEngine`],
//! call [`HardwareEngine::discover`] for the static hardware inventory and
//! [`HardwareEngine::collect`] for live telemetry. Every value is reported as a
//! [`models::metric::Metric`] carrying its unit, source, availability and
//! permission requirement; unavailable values are never fabricated.
//!
//! ## Read-only by design
//!
//! All kernel access goes through [`fs::ReadOnlyRoot`], which has no write API.
//! External tools (disabled by default) are restricted to an allow-list with
//! fixed arguments, a timeout and no shell. See `SECURITY.md`.
//!
//! ## Example
//!
//! ```no_run
//! use amo_hardware::HardwareEngine;
//!
//! # fn main() -> amo_hardware::Result<()> {
//! let engine = HardwareEngine::new();
//! let inventory = engine.discover()?;
//! let snapshot = engine.collect()?;
//! println!("{} {}", inventory.cpu.architecture, snapshot.cpu.usage.availability.as_str());
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

pub mod access;
pub mod backends;
pub mod capabilities;
pub mod collectors;
pub mod devicetree;
pub mod edid;
pub mod engine;
pub mod error;
pub mod exec;
pub mod fs;
pub mod gpu;
pub mod models;
pub mod nvme;
pub mod plugins;
pub mod serialization;
pub mod smbios;
pub mod syscall;
pub mod util;
pub mod vendor;

pub use engine::{HardwareEngine, HardwareEngineBuilder};
pub use error::{Error, Result};

/// Schema family version of all JSON documents.
pub const SCHEMA_VERSION: &str = serialization::SCHEMA_VERSION;
