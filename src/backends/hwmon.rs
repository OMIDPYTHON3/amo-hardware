//! hwmon enumeration and unit scaling (`/sys/class/hwmon`).
//!
//! The kernel exposes temperature, voltage, fan, power, current, energy and
//! humidity inputs here. Raw values are in driver-specific units (millidegrees,
//! millivolts, microwatts, ...); this module converts them to SI units.

use crate::fs::ReadOnlyRoot;
use std::path::{Path, PathBuf};

/// One hwmon chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HwmonChip {
    /// Index (`hwmon0` -> 0).
    pub index: u32,
    /// Driver name (`coretemp`, `amdgpu`, ...).
    pub name: String,
    /// sysfs directory.
    pub path: PathBuf,
    /// Associated device directory, when the chip is bound to one.
    pub device: Option<PathBuf>,
}

/// Enumerate all hwmon chips.
pub fn scan(fs: &ReadOnlyRoot) -> Vec<HwmonChip> {
    let mut chips = Vec::new();
    for dir in fs.read_dir_opt(&fs.sys_path("class/hwmon")) {
        let Some(file) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(index) = file
            .strip_prefix("hwmon")
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let Some(name) = fs.read_trimmed(&dir.join("name")) else {
            continue;
        };
        let device = fs.resolve_link(&dir.join("device"));
        chips.push(HwmonChip {
            index,
            name,
            path: dir,
            device,
        });
    }
    chips.sort_by_key(|c| c.index);
    chips
}

/// Chips whose driver name matches one of `names`.
pub fn by_name(fs: &ReadOnlyRoot, names: &[&str]) -> Vec<HwmonChip> {
    scan(fs)
        .into_iter()
        .filter(|c| names.iter().any(|n| c.name.eq_ignore_ascii_case(n)))
        .collect()
}

/// Kind of a hwmon input file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    /// Temperature (`tempN_*`).
    Temperature,
    /// Voltage (`inN_*`).
    Voltage,
    /// Fan speed (`fanN_*`).
    Fan,
    /// Power (`powerN_*`).
    Power,
    /// Current (`currN_*`).
    Current,
    /// Energy (`energyN_*`).
    Energy,
    /// Humidity (`humidityN_*`).
    Humidity,
    /// Frequency (`freqN_*`).
    Frequency,
}

impl InputKind {
    /// Parse the file-name prefix.
    pub fn from_prefix(prefix: &str) -> Option<Self> {
        Some(match prefix {
            "temp" => InputKind::Temperature,
            "in" => InputKind::Voltage,
            "fan" => InputKind::Fan,
            "power" => InputKind::Power,
            "curr" => InputKind::Current,
            "energy" => InputKind::Energy,
            "humidity" => InputKind::Humidity,
            "freq" => InputKind::Frequency,
            _ => return None,
        })
    }

    /// Convert a raw sysfs value to SI units.
    pub fn scale(self, raw: f64) -> f64 {
        match self {
            InputKind::Temperature => raw / 1000.0,
            InputKind::Voltage => raw / 1000.0,
            InputKind::Fan => raw,
            InputKind::Power => raw / 1_000_000.0,
            InputKind::Current => raw / 1000.0,
            InputKind::Energy => raw / 1_000_000.0,
            InputKind::Humidity => raw / 1000.0,
            InputKind::Frequency => raw,
        }
    }
}

/// One discovered hwmon input.
#[derive(Debug, Clone, PartialEq)]
pub struct HwmonInput {
    /// Chip that owns the input.
    pub chip: HwmonChip,
    /// Input kind.
    pub kind: InputKind,
    /// Input index (`temp1` -> 1).
    pub index: u32,
    /// `*_input` file.
    pub path: PathBuf,
    /// Label, when the driver provides one.
    pub label: Option<String>,
    /// `*_max` value in SI units.
    pub max: Option<f64>,
    /// `*_crit` value in SI units.
    pub crit: Option<f64>,
    /// `*_alarm` flag.
    pub alarm: Option<bool>,
}

impl HwmonInput {
    /// Read the current value in SI units.
    pub fn value(&self, fs: &ReadOnlyRoot) -> Option<f64> {
        fs.read_f64(&self.path).map(|raw| self.kind.scale(raw))
    }

    /// Stable id (`hwmon0/temp1`).
    pub fn id(&self) -> String {
        format!(
            "hwmon{}/{}{}",
            self.chip.index,
            prefix(self.kind),
            self.index
        )
    }
}

fn prefix(kind: InputKind) -> &'static str {
    match kind {
        InputKind::Temperature => "temp",
        InputKind::Voltage => "in",
        InputKind::Fan => "fan",
        InputKind::Power => "power",
        InputKind::Current => "curr",
        InputKind::Energy => "energy",
        InputKind::Humidity => "humidity",
        InputKind::Frequency => "freq",
    }
}

/// Enumerate the inputs of one chip.
pub fn inputs(fs: &ReadOnlyRoot, chip: &HwmonChip) -> Vec<HwmonInput> {
    let mut out = Vec::new();
    for entry in fs.read_dir_opt(&chip.path) {
        let Some(name) = entry.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(stem) = name.strip_suffix("_input") else {
            continue;
        };
        let digits: String = stem.chars().filter(|c| c.is_ascii_digit()).collect();
        let prefix_str: String = stem.chars().take_while(|c| !c.is_ascii_digit()).collect();
        let (Some(kind), Ok(index)) = (InputKind::from_prefix(&prefix_str), digits.parse::<u32>())
        else {
            continue;
        };
        let label = fs.read_trimmed(&chip.path.join(format!("{stem}_label")));
        let max = fs
            .read_f64(&chip.path.join(format!("{stem}_max")))
            .map(|v| kind.scale(v));
        let crit = fs
            .read_f64(&chip.path.join(format!("{stem}_crit")))
            .map(|v| kind.scale(v));
        let alarm = fs
            .read_string_opt(&chip.path.join(format!("{stem}_alarm")))
            .map(|s| s.trim() != "0");
        out.push(HwmonInput {
            chip: chip.clone(),
            kind,
            index,
            path: entry,
            label,
            max,
            crit,
            alarm,
        });
    }
    out.sort_by_key(|a| (a.kind as u8, a.index));
    out
}

/// Read a temperature input from a chip by index.
pub fn temperature(fs: &ReadOnlyRoot, chip: &HwmonChip, index: u32) -> Option<f64> {
    fs.read_f64(&chip.path.join(format!("temp{index}_input")))
        .map(|v| v / 1000.0)
}

/// Read a labelled temperature input.
pub fn temperature_labeled(fs: &ReadOnlyRoot, chip: &HwmonChip, label: &str) -> Option<f64> {
    for input in inputs(fs, chip) {
        if input.kind == InputKind::Temperature
            && input
                .label
                .as_deref()
                .is_some_and(|l| l.eq_ignore_ascii_case(label))
        {
            return input.value(fs);
        }
    }
    None
}

/// Path of a hwmon directory as a string.
pub fn path_string(path: &Path) -> String {
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_units() {
        assert_eq!(InputKind::Temperature.scale(42_000.0), 42.0);
        assert_eq!(InputKind::Voltage.scale(1200.0), 1.2);
        assert_eq!(InputKind::Power.scale(15_000_000.0), 15.0);
        assert_eq!(InputKind::Fan.scale(1200.0), 1200.0);
        assert_eq!(InputKind::Energy.scale(1_000_000.0), 1.0);
    }

    #[test]
    fn parses_prefixes() {
        assert_eq!(InputKind::from_prefix("temp"), Some(InputKind::Temperature));
        assert_eq!(InputKind::from_prefix("in"), Some(InputKind::Voltage));
        assert_eq!(InputKind::from_prefix("nope"), None);
    }
}
