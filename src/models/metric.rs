//! The metric model: every measured value carries its unit, source,
//! availability, permission requirement and measurement semantics.
//!
//! The model is deliberately explicit: a metric that cannot be read is never
//! represented as `0`. Consumers can distinguish "hardware does not expose
//! this" from "not permitted" from "temporarily unavailable".

use crate::util::time::Timestamp;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Physical unit of a metric.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// Dimensionless value.
    None,
    /// Percentage in the range 0..=100.
    Percent,
    /// Byte count.
    Bytes,
    /// Byte rate.
    BytesPerSecond,
    /// Data rate in megabits per second (network link speed).
    MegabitsPerSecond,
    /// Frequency in hertz.
    Hertz,
    /// Frequency in megahertz.
    Megahertz,
    /// Power in watts.
    Watts,
    /// Electric potential in volts.
    Volts,
    /// Electric current in amperes.
    Amperes,
    /// Temperature in degrees Celsius.
    Celsius,
    /// Rotational speed in revolutions per minute.
    Rpm,
    /// Duration in seconds.
    Seconds,
    /// Duration in milliseconds.
    Milliseconds,
    /// Energy in joules.
    Joules,
    /// Energy in watt-hours.
    WattHours,
    /// Charge in ampere-hours.
    AmpereHours,
    /// A monotonic or event count.
    Count,
    /// A ratio without a unit (e.g. link utilisation).
    Ratio,
    /// Signal level in dBm.
    DecibelMilliwatt,
    /// A discrete state (string valued).
    State,
}

/// Whether a metric could be obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    /// The value is present and was read successfully.
    Supported,
    /// The hardware or driver does not expose this metric at all.
    Unsupported,
    /// The interface exists but the value could not be read right now.
    Unavailable,
    /// Reading requires a permission the process does not have.
    PermissionDenied,
    /// The value exists but is momentarily not readable (device busy, ...).
    TemporarilyUnavailable,
    /// No matching hardware was detected.
    HardwareNotDetected,
    /// A backend reported an error while reading the value.
    Error,
}

impl Availability {
    /// True only when a value is present.
    pub fn has_value(self) -> bool {
        matches!(self, Availability::Supported)
    }

    /// Short stable label used in JSON and logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Availability::Supported => "supported",
            Availability::Unsupported => "unsupported",
            Availability::Unavailable => "unavailable",
            Availability::PermissionDenied => "permission_denied",
            Availability::TemporarilyUnavailable => "temporarily_unavailable",
            Availability::HardwareNotDetected => "hardware_not_detected",
            Availability::Error => "error",
        }
    }
}

/// Permission requirement of a metric source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// World-readable, no special privileges.
    None,
    /// Requires elevated (root / CAP_SYS_ADMIN) read access.
    Elevated,
    /// Not known in advance.
    Unknown,
}

/// Semantics of the measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeasurementType {
    /// A point-in-time value.
    Gauge,
    /// A monotonically increasing event counter.
    Counter,
    /// A total (e.g. installed capacity).
    Total,
    /// A discrete state.
    State,
    /// Static inventory information.
    Static,
    /// A per-second rate derived from counters.
    Rate,
    /// A latency / duration measurement.
    Latency,
}

/// Where a value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Linux sysfs.
    Sysfs,
    /// Linux procfs.
    Procfs,
    /// Device tree.
    Devicetree,
    /// SMBIOS / DMI tables.
    Smbios,
    /// EDID display data.
    Edid,
    /// NVIDIA NVML.
    Nvml,
    /// Direct Rendering Manager.
    Drm,
    /// A kernel ioctl (read-only).
    Ioctl,
    /// The sysinfo crate backend.
    Sysinfo,
    /// The procfs crate backend.
    ProcfsCrate,
    /// An allow-listed external read-only tool.
    ExternalTool,
    /// Computed from other values.
    Derived,
    /// Provided by a plugin.
    Plugin,
}

/// Fully qualified origin of a value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Source {
    /// Interface family.
    pub kind: SourceKind,
    /// File, device or tool that provided the value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Extra detail (tool arguments, NVML field, ...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Source {
    /// Build a source with a path.
    pub fn new(kind: SourceKind, path: impl Into<String>) -> Self {
        Source {
            kind,
            path: Some(path.into()),
            detail: None,
        }
    }

    /// Add detail.
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Linux sysfs path.
    pub fn sysfs(path: impl Into<String>) -> Self {
        Self::new(SourceKind::Sysfs, path)
    }

    /// Linux procfs path.
    pub fn procfs(path: impl Into<String>) -> Self {
        Self::new(SourceKind::Procfs, path)
    }

    /// Device tree property.
    pub fn devicetree(path: impl Into<String>) -> Self {
        Self::new(SourceKind::Devicetree, path)
    }

    /// SMBIOS structure.
    pub fn smbios(detail: impl Into<String>) -> Self {
        Source {
            kind: SourceKind::Smbios,
            path: Some("/sys/firmware/dmi/tables/DMI".into()),
            detail: Some(detail.into()),
        }
    }

    /// EDID blob.
    pub fn edid(path: impl Into<String>) -> Self {
        Self::new(SourceKind::Edid, path)
    }

    /// NVML field.
    pub fn nvml(detail: impl Into<String>) -> Self {
        Source {
            kind: SourceKind::Nvml,
            path: None,
            detail: Some(detail.into()),
        }
    }

    /// DRM interface.
    pub fn drm(path: impl Into<String>) -> Self {
        Self::new(SourceKind::Drm, path)
    }

    /// Kernel ioctl (read-only).
    pub fn ioctl(path: impl Into<String>, detail: impl Into<String>) -> Self {
        Source {
            kind: SourceKind::Ioctl,
            path: Some(path.into()),
            detail: Some(detail.into()),
        }
    }

    /// sysinfo crate.
    pub fn sysinfo(detail: impl Into<String>) -> Self {
        Source {
            kind: SourceKind::Sysinfo,
            path: None,
            detail: Some(detail.into()),
        }
    }

    /// procfs crate.
    pub fn procfs_crate(path: impl Into<String>) -> Self {
        Self::new(SourceKind::ProcfsCrate, path)
    }

    /// Allow-listed external tool.
    pub fn external(tool: impl Into<String>, args: impl Into<String>) -> Self {
        Source {
            kind: SourceKind::ExternalTool,
            path: Some(tool.into()),
            detail: Some(args.into()),
        }
    }

    /// Derived value.
    pub fn derived(detail: impl Into<String>) -> Self {
        Source {
            kind: SourceKind::Derived,
            path: None,
            detail: Some(detail.into()),
        }
    }

    /// Plugin provided value.
    pub fn plugin(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Source {
            kind: SourceKind::Plugin,
            path: Some(name.into()),
            detail: Some(detail.into()),
        }
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.path, &self.detail) {
            (Some(p), Some(d)) => write!(f, "{:?}:{p} ({d})", self.kind),
            (Some(p), None) => write!(f, "{:?}:{p}", self.kind),
            (None, Some(d)) => write!(f, "{:?}:{d}", self.kind),
            (None, None) => write!(f, "{:?}", self.kind),
        }
    }
}

/// A metric with provenance and availability information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metric<T> {
    /// The measured value, present only when `availability == supported`.
    pub value: Option<T>,
    /// Physical unit.
    pub unit: Unit,
    /// Where the value came from.
    pub source: Source,
    /// When the value was sampled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<Timestamp>,
    /// Availability status.
    pub availability: Availability,
    /// Permission requirement.
    pub permission: Permission,
    /// Measurement semantics.
    pub measurement: MeasurementType,
    /// Human readable error detail, when any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl<T> Metric<T> {
    fn base(
        unit: Unit,
        source: Source,
        availability: Availability,
        measurement: MeasurementType,
    ) -> Self {
        Metric {
            value: None,
            unit,
            source,
            timestamp: None,
            availability,
            permission: Permission::None,
            measurement,
            error: None,
        }
    }

    /// A successfully read gauge.
    pub fn supported(value: T, unit: Unit, source: Source) -> Self {
        Metric {
            value: Some(value),
            unit,
            source,
            timestamp: None,
            availability: Availability::Supported,
            permission: Permission::None,
            measurement: MeasurementType::Gauge,
            error: None,
        }
    }

    /// A successfully read value with explicit measurement semantics.
    pub fn measured(value: T, unit: Unit, source: Source, measurement: MeasurementType) -> Self {
        let mut m = Self::supported(value, unit, source);
        m.measurement = measurement;
        m
    }

    /// The hardware or driver does not expose this metric.
    pub fn unsupported(unit: Unit, source: Source) -> Self {
        Self::base(
            unit,
            source,
            Availability::Unsupported,
            MeasurementType::Gauge,
        )
    }

    /// The metric exists but is currently unreadable.
    pub fn unavailable(unit: Unit, source: Source) -> Self {
        Self::base(
            unit,
            source,
            Availability::Unavailable,
            MeasurementType::Gauge,
        )
    }

    /// Reading requires privileges the process does not have.
    pub fn permission_denied(unit: Unit, source: Source) -> Self {
        let mut m = Self::base(
            unit,
            source,
            Availability::PermissionDenied,
            MeasurementType::Gauge,
        );
        m.permission = Permission::Elevated;
        m
    }

    /// Momentarily unavailable (device busy, hot-unplug, ...).
    pub fn temporarily_unavailable(unit: Unit, source: Source) -> Self {
        Self::base(
            unit,
            source,
            Availability::TemporarilyUnavailable,
            MeasurementType::Gauge,
        )
    }

    /// No matching hardware was detected.
    pub fn not_detected(unit: Unit, source: Source) -> Self {
        Self::base(
            unit,
            source,
            Availability::HardwareNotDetected,
            MeasurementType::Gauge,
        )
    }

    /// A backend error.
    pub fn error(message: impl Into<String>, unit: Unit, source: Source) -> Self {
        let mut m = Self::base(unit, source, Availability::Error, MeasurementType::Gauge);
        m.error = Some(message.into());
        m
    }

    /// Map an I/O error to the availability model.
    pub fn from_io_error(err: &std::io::Error, unit: Unit, source: Source) -> Self {
        use std::io::ErrorKind;

        match err.kind() {
            ErrorKind::PermissionDenied => Self::permission_denied(unit, source),
            ErrorKind::NotFound => Self::unsupported(unit, source),
            ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted => {
                Self::temporarily_unavailable(unit, source)
            }
            _ => Self::error(err.to_string(), unit, source),
        }
    }

    /// Attach a timestamp.
    pub fn at(mut self, timestamp: Timestamp) -> Self {
        self.timestamp = Some(timestamp);
        self
    }

    /// Attach a timestamp if one is provided.
    pub fn at_opt(mut self, timestamp: Option<Timestamp>) -> Self {
        self.timestamp = timestamp;
        self
    }

    /// Declare the permission requirement.
    pub fn with_permission(mut self, permission: Permission) -> Self {
        self.permission = permission;
        self
    }

    /// Override measurement semantics.
    pub fn with_measurement(mut self, measurement: MeasurementType) -> Self {
        self.measurement = measurement;
        self
    }

    /// True when a value is present.
    pub fn is_available(&self) -> bool {
        self.availability.has_value() && self.value.is_some()
    }

    /// Transform the value while preserving metadata.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Metric<U> {
        Metric {
            value: self.value.map(f),
            unit: self.unit,
            source: self.source,
            timestamp: self.timestamp,
            availability: self.availability,
            permission: self.permission,
            measurement: self.measurement,
            error: self.error,
        }
    }

    /// Convert a numeric metric to `f64` (for uniform JSON reports).
    pub fn as_f64(self) -> Metric<f64>
    where
        T: Into<f64>,
    {
        self.map(Into::into)
    }
}

impl Metric<f64> {
    /// Round the value to `decimals` places if present.
    pub fn rounded(mut self, decimals: u32) -> Self {
        if let Some(v) = self.value {
            let f = 10f64.powi(decimals as i32);
            self.value = Some((v * f).round() / f);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn supported_metric_has_value() {
        let m = Metric::supported(42u64, Unit::Count, Source::sysfs("/sys/x"));
        assert!(m.is_available());
        assert_eq!(m.value, Some(42));
    }

    #[test]
    fn unavailable_never_fabricates_zero() {
        let m = Metric::<u64>::permission_denied(Unit::Count, Source::sysfs("/sys/x"));
        assert_eq!(m.value, None);
        assert!(!m.is_available());
        assert_eq!(m.availability, Availability::PermissionDenied);
        assert_eq!(m.permission, Permission::Elevated);
    }

    #[test]
    fn io_error_mapping() {
        let e = io::Error::from(io::ErrorKind::PermissionDenied);
        let m = Metric::<u64>::from_io_error(&e, Unit::Bytes, Source::sysfs("/sys/x"));
        assert_eq!(m.availability, Availability::PermissionDenied);

        let e = io::Error::from(io::ErrorKind::NotFound);
        let m = Metric::<u64>::from_io_error(&e, Unit::Bytes, Source::sysfs("/sys/x"));
        assert_eq!(m.availability, Availability::Unsupported);
    }

    #[test]
    fn roundtrip_json() {
        let m = Metric::supported(
            37.5f64,
            Unit::Celsius,
            Source::sysfs("/sys/hwmon/temp1_input"),
        )
        .at(Timestamp::from_unix_ms(1_700_000_000_000));
        let json = serde_json::to_string(&m).unwrap();
        let back: Metric<f64> = serde_json::from_str(&json).unwrap();
        assert_eq!(m, back);
        assert!(json.contains("\"unit\":\"celsius\""));
        assert!(json.contains("\"availability\":\"supported\""));
    }

    #[test]
    fn map_preserves_metadata() {
        let m = Metric::supported(2u64, Unit::Count, Source::sysfs("/sys/x"));
        let f = m.map(|v| v as f64 * 1.5);
        assert_eq!(f.value, Some(3.0));
        assert_eq!(f.unit, Unit::Count);
    }
}
