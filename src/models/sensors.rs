//! Sensor (hwmon / thermal zone) models.

use crate::models::metric::{Metric, Unit};
use serde::{Deserialize, Serialize};

/// Sensor category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensorKind {
    /// Temperature.
    Temperature,
    /// Voltage.
    Voltage,
    /// Fan speed.
    Fan,
    /// Power.
    Power,
    /// Current.
    Current,
    /// Energy.
    Energy,
    /// Humidity.
    Humidity,
    /// Frequency.
    Frequency,
    /// Other / unknown.
    Other,
}

impl SensorKind {
    /// Unit associated with the sensor kind.
    pub fn unit(self) -> Unit {
        match self {
            SensorKind::Temperature => Unit::Celsius,
            SensorKind::Voltage => Unit::Volts,
            SensorKind::Fan => Unit::Rpm,
            SensorKind::Power => Unit::Watts,
            SensorKind::Current => Unit::Amperes,
            SensorKind::Energy => Unit::Joules,
            SensorKind::Humidity => Unit::Percent,
            SensorKind::Frequency => Unit::Hertz,
            SensorKind::Other => Unit::None,
        }
    }
}

/// Hardware role of an hwmon chip, when identifiable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensorCategory {
    /// CPU.
    Cpu,
    /// GPU.
    Gpu,
    /// Motherboard / Super I/O.
    Motherboard,
    /// Storage.
    Storage,
    /// Battery / charger.
    Battery,
    /// Network.
    Network,
    /// Other.
    Other,
}

/// One sensor exposed by an hwmon chip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SensorDescriptor {
    /// Stable id (`hwmon0/temp1`).
    pub id: String,
    /// hwmon chip name (`coretemp`, `amdgpu`, ...).
    pub chip: String,
    /// Sensor index.
    pub index: u32,
    /// Sensor kind.
    pub kind: SensorKind,
    /// Label from the driver, when present.
    pub label: Option<String>,
    /// Unit.
    pub unit: Unit,
    /// sysfs path.
    pub path: String,
    /// Maximum value.
    pub max: Metric<f64>,
    /// Critical value.
    pub crit: Metric<f64>,
    /// Alarm flag.
    pub alarm: Metric<bool>,
}

/// An hwmon chip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HwmonChip {
    /// Index (`hwmon0` -> 0).
    pub index: u32,
    /// Chip name from the driver.
    pub name: String,
    /// sysfs directory.
    pub path: String,
    /// Associated device path, when any.
    pub device: Option<String>,
    /// Hardware role.
    pub category: SensorCategory,
    /// Sensors on this chip.
    pub sensors: Vec<SensorDescriptor>,
}

/// A thermal zone trip point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TripPoint {
    /// Trip index.
    pub index: u32,
    /// Trip type (`passive`, `critical`, `hot`, ...).
    pub kind: Option<String>,
    /// Temperature.
    pub temperature: Metric<f64>,
}

/// A kernel thermal zone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThermalZone {
    /// Zone index.
    pub index: u32,
    /// Zone type (`x86_pkg_temp`, `cpu-thermal`, ...).
    pub kind: Option<String>,
    /// sysfs path.
    pub path: String,
    /// Current temperature.
    pub temperature: Metric<f64>,
    /// Policy.
    pub policy: Option<String>,
    /// Trip points.
    pub trip_points: Vec<TripPoint>,
}

/// Sensor inventory.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SensorInventory {
    /// hwmon chips.
    pub hwmon: Vec<HwmonChip>,
    /// Thermal zones.
    pub thermal_zones: Vec<ThermalZone>,
}

/// One live sensor reading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SensorReading {
    /// Descriptor id.
    pub id: String,
    /// Chip name.
    pub chip: String,
    /// Label.
    pub label: Option<String>,
    /// Kind.
    pub kind: SensorKind,
    /// Value with provenance.
    pub value: Metric<f64>,
    /// Unit.
    pub unit: Unit,
}
