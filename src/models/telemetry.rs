//! The aggregate live telemetry snapshot document.

use crate::models::cpu::CpuTelemetry;
use crate::models::gpu::GpuTelemetry;
use crate::models::inventory::BackendError;
use crate::models::memory::MemoryTelemetry;
use crate::models::network::NetworkTelemetry;
use crate::models::plugin::PluginRecord;
use crate::models::power::PowerTelemetry;
use crate::models::sensors::SensorReading;
use crate::models::storage::StorageTelemetry;
use crate::models::system::SystemTelemetry;
use crate::util::time::Timestamp;

/// One complete telemetry sample.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// Capture time.
    pub captured_at: Timestamp,
    /// System uptime / load.
    pub system: SystemTelemetry,
    /// CPU telemetry.
    pub cpu: CpuTelemetry,
    /// GPU telemetry.
    pub gpus: Vec<GpuTelemetry>,
    /// Memory telemetry.
    pub memory: MemoryTelemetry,
    /// Storage telemetry.
    pub storage: Vec<StorageTelemetry>,
    /// Network telemetry.
    pub network: Vec<NetworkTelemetry>,
    /// Sensor readings.
    pub sensors: Vec<SensorReading>,
    /// Power telemetry.
    pub power: PowerTelemetry,
    /// Plugin records.
    pub plugins: Vec<PluginRecord>,
    /// Non-fatal errors.
    pub errors: Vec<BackendError>,
}
