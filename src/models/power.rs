//! Power supply, battery and powercap models.

use crate::models::metric::Metric;
use serde::{Deserialize, Serialize};

/// Kind of power supply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerSupplyKind {
    /// Battery.
    Battery,
    /// AC adapter.
    Ac,
    /// USB-C / USB PD supply.
    Usb,
    /// Mains.
    Mains,
    /// Wireless charger.
    Wireless,
    /// Other.
    Other,
}

/// Static power supply information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerSupplyInfo {
    /// Name (`BAT0`, `AC`, ...).
    pub name: String,
    /// Kind.
    pub kind: PowerSupplyKind,
    /// Manufacturer.
    pub manufacturer: Option<String>,
    /// Model.
    pub model: Option<String>,
    /// Serial.
    pub serial: Option<String>,
    /// Technology (`Li-ion`, ...).
    pub technology: Option<String>,
    /// sysfs path.
    pub path: String,
}

/// Live power supply readings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerSupplyReading {
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: PowerSupplyKind,
    /// Status (`Charging`, `Discharging`, `Full`, ...).
    pub status: Option<String>,
    /// Charge percentage.
    pub capacity: Metric<f64>,
    /// Health (`Good`, ...).
    pub health: Metric<String>,
    /// Charge cycles.
    pub cycles: Metric<u64>,
    /// Voltage.
    pub voltage: Metric<f64>,
    /// Current.
    pub current: Metric<f64>,
    /// Power.
    pub power: Metric<f64>,
    /// Energy now.
    pub energy_now: Metric<f64>,
    /// Energy when full.
    pub energy_full: Metric<f64>,
    /// Design energy.
    pub energy_design: Metric<f64>,
    /// Charge now.
    pub charge_now: Metric<f64>,
    /// Charge when full.
    pub charge_full: Metric<f64>,
    /// Temperature.
    pub temperature: Metric<f64>,
    /// AC online state.
    pub online: Metric<bool>,
}

/// Static powercap domain information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerCapDomainInfo {
    /// Domain name (`package-0`, `core`, ...).
    pub name: String,
    /// sysfs path.
    pub path: String,
    /// Constraint 0 name.
    pub constraint_0_name: Option<String>,
    /// Constraint 1 name.
    pub constraint_1_name: Option<String>,
}

/// Live powercap readings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerCapReading {
    /// Domain name.
    pub name: String,
    /// Energy counter (microjoules).
    pub energy: Metric<u64>,
    /// Maximum energy range.
    pub max_energy_range: Metric<u64>,
    /// Power derived from the energy delta (when a previous sample exists).
    pub power: Metric<f64>,
    /// Constraint 0 limit (PL1).
    pub limit_0: Metric<f64>,
    /// Constraint 1 limit (PL2).
    pub limit_1: Metric<f64>,
    /// Constraint 0 maximum.
    pub max_limit_0: Metric<f64>,
}

/// Power inventory.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerInventory {
    /// Power supplies.
    pub supplies: Vec<PowerSupplyInfo>,
    /// Powercap domains.
    pub domains: Vec<PowerCapDomainInfo>,
}

/// Power telemetry.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerTelemetry {
    /// Power supply readings.
    pub supplies: Vec<PowerSupplyReading>,
    /// Powercap readings.
    pub domains: Vec<PowerCapReading>,
}
