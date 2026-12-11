//! The aggregate hardware inventory document.

use crate::capabilities::Capabilities;
use crate::models::cpu::CpuInventory;
use crate::models::gpu::GpuDevice;
use crate::models::memory::MemoryInventory;
use crate::models::metric::Availability;
use crate::models::motherboard::MotherboardInventory;
use crate::models::network::NetworkInventory;
use crate::models::plugin::PluginRecord;
use crate::models::power::PowerInventory;
use crate::models::sensors::SensorInventory;
use crate::models::storage::StorageInventory;
use crate::models::system::SystemInfo;
use crate::util::time::Timestamp;
use serde::{Deserialize, Serialize};

/// Schema identifier of the inventory document.
pub const INVENTORY_SCHEMA: &str = "amo-hardware/inventory/v1";

/// A non-fatal backend error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackendError {
    /// Backend / collector id.
    pub backend: String,
    /// Category.
    pub category: String,
    /// Error message.
    pub message: String,
    /// Availability state caused by the error.
    pub availability: Availability,
}

impl BackendError {
    /// Build an error record.
    pub fn new(
        backend: impl Into<String>,
        category: impl Into<String>,
        message: impl Into<String>,
        availability: Availability,
    ) -> Self {
        BackendError {
            backend: backend.into(),
            category: category.into(),
            message: message.into(),
            availability,
        }
    }
}

/// Complete static hardware inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Inventory {
    /// Schema version.
    pub schema_version: String,
    /// Generation time.
    pub generated_at: Timestamp,
    /// System / OS information.
    pub system: SystemInfo,
    /// CPU.
    pub cpu: CpuInventory,
    /// GPUs.
    pub gpus: Vec<GpuDevice>,
    /// Memory.
    pub memory: MemoryInventory,
    /// Storage.
    pub storage: StorageInventory,
    /// Network.
    pub network: NetworkInventory,
    /// Motherboard / firmware / buses.
    pub motherboard: MotherboardInventory,
    /// Sensors.
    pub sensors: SensorInventory,
    /// Power.
    pub power: PowerInventory,
    /// Available interfaces and backends.
    pub capabilities: Capabilities,
    /// Plugin records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<PluginRecord>,
    /// Non-fatal errors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<BackendError>,
}
