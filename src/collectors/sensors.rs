//! Sensors collector: hwmon chips and thermal zones.

use crate::backends::hwmon::{self, HwmonInput, InputKind};
use crate::collectors::Ctx;
use crate::models::metric::{Metric, Source, Unit};
use crate::models::sensors::{
    HwmonChip, SensorCategory, SensorDescriptor, SensorInventory, SensorKind, SensorReading,
    ThermalZone, TripPoint,
};
use crate::util::parsers::parse_f64;

/// Collect the static sensor inventory.
pub fn collect_inventory(ctx: &Ctx) -> SensorInventory {
    let fs = ctx.fs;
    let hwmon = hwmon::scan(fs)
        .into_iter()
        .map(|chip| {
            let sensors = hwmon::inputs(fs, &chip)
                .into_iter()
                .map(|input| descriptor(&input))
                .collect();
            HwmonChip {
                index: chip.index,
                category: category_for(&chip.name),
                name: chip.name,
                path: chip.path.display().to_string(),
                device: chip.device.map(|d| d.display().to_string()),
                sensors,
            }
        })
        .collect();

    let thermal_zones = fs
        .read_dir_opt(&fs.sys_path("class/thermal"))
        .into_iter()
        .filter_map(|dir| {
            let name = dir.file_name()?.to_str()?;
            let index = name.strip_prefix("thermal_zone")?.parse::<u32>().ok()?;
            let kind = fs.read_trimmed(&dir.join("type"));
            let temperature = read_temp_metric(fs, &dir.join("temp"));
            let policy = fs.read_trimmed(&dir.join("policy"));
            let mut trip_points = Vec::new();
            for i in 0..16u32 {
                let temp_path = dir.join(format!("trip_point_{i}_temp"));
                if !temp_path.exists() {
                    break;
                }
                trip_points.push(TripPoint {
                    index: i,
                    kind: fs.read_trimmed(&dir.join(format!("trip_point_{i}_type"))),
                    temperature: read_temp_metric(fs, &temp_path),
                });
            }
            Some(ThermalZone {
                index,
                kind,
                path: dir.display().to_string(),
                temperature,
                policy,
                trip_points,
            })
        })
        .collect();

    SensorInventory {
        hwmon,
        thermal_zones,
    }
}

/// Collect live sensor readings.
pub fn collect_telemetry(ctx: &Ctx) -> Vec<SensorReading> {
    let fs = ctx.fs;
    let mut out = Vec::new();
    for chip in hwmon::scan(fs) {
        for input in hwmon::inputs(fs, &chip) {
            let kind = sensor_kind(input.kind);
            let unit = kind.unit();
            let source = Source::sysfs(input.path.display().to_string());
            let value = read_scaled(fs, &input, unit, source);
            out.push(SensorReading {
                id: input.id(),
                chip: chip.name.clone(),
                label: input.label.clone(),
                kind,
                value,
                unit,
            });
        }
    }
    for zone in fs.read_dir_opt(&fs.sys_path("class/thermal")) {
        let Some(index) = zone
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("thermal_zone"))
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let kind = fs
            .read_trimmed(&zone.join("type"))
            .unwrap_or_else(|| "thermal".into());
        out.push(SensorReading {
            id: format!("thermal_zone{index}"),
            chip: kind,
            label: None,
            kind: SensorKind::Temperature,
            value: read_temp_metric(fs, &zone.join("temp")),
            unit: Unit::Celsius,
        });
    }
    out
}

fn descriptor(input: &HwmonInput) -> SensorDescriptor {
    let unit = sensor_kind(input.kind).unit();
    let path = input.path.display().to_string();
    let opt = |v: Option<f64>| -> Metric<f64> {
        match v {
            Some(v) => Metric::supported(v, unit, Source::sysfs(path.clone())),
            None => Metric::unsupported(unit, Source::sysfs(path.clone())),
        }
    };
    SensorDescriptor {
        id: input.id(),
        chip: input.chip.name.clone(),
        index: input.index,
        kind: sensor_kind(input.kind),
        label: input.label.clone(),
        unit,
        path: path.clone(),
        max: opt(input.max),
        crit: opt(input.crit),
        alarm: match input.alarm {
            Some(v) => Metric::supported(
                v,
                Unit::State,
                Source::sysfs(input.path.display().to_string()),
            ),
            None => {
                Metric::unsupported(Unit::State, Source::sysfs(input.path.display().to_string()))
            }
        },
    }
}

fn read_scaled(
    fs: &crate::fs::ReadOnlyRoot,
    input: &HwmonInput,
    unit: Unit,
    source: Source,
) -> Metric<f64> {
    match fs.read_string(&input.path) {
        Ok(text) => match parse_f64(&text) {
            Some(raw) => Metric::supported(input.kind.scale(raw), unit, source),
            None => Metric::error("unparsable sensor value", unit, source),
        },
        Err(e) => Metric::from_io_error(&e, unit, source),
    }
}

fn read_temp_metric(fs: &crate::fs::ReadOnlyRoot, path: &std::path::Path) -> Metric<f64> {
    let source = Source::sysfs(path.display().to_string());
    match fs.read_string(path) {
        Ok(text) => match parse_f64(&text) {
            Some(mc) => Metric::supported(mc / 1000.0, Unit::Celsius, source),
            None => Metric::error("unparsable temperature", Unit::Celsius, source),
        },
        Err(e) => Metric::from_io_error(&e, Unit::Celsius, source),
    }
}

fn sensor_kind(kind: InputKind) -> SensorKind {
    match kind {
        InputKind::Temperature => SensorKind::Temperature,
        InputKind::Voltage => SensorKind::Voltage,
        InputKind::Fan => SensorKind::Fan,
        InputKind::Power => SensorKind::Power,
        InputKind::Current => SensorKind::Current,
        InputKind::Energy => SensorKind::Energy,
        InputKind::Humidity => SensorKind::Humidity,
        InputKind::Frequency => SensorKind::Frequency,
    }
}

/// Classify an hwmon chip by its driver name.
pub fn category_for(name: &str) -> SensorCategory {
    let n = name.to_ascii_lowercase();
    if matches!(
        n.as_str(),
        "coretemp" | "k10temp" | "zenpower" | "cpu_thermal" | "soc_thermal" | "k8temp"
    ) {
        SensorCategory::Cpu
    } else if n.contains("gpu")
        || matches!(
            n.as_str(),
            "amdgpu"
                | "radeon"
                | "nouveau"
                | "nvidia"
                | "i915"
                | "xe"
                | "panfrost"
                | "mali"
                | "msm"
                | "kgsl"
                | "v3d"
        )
    {
        SensorCategory::Gpu
    } else if matches!(n.as_str(), "nvme" | "drivetemp" | "sd") {
        SensorCategory::Storage
    } else if n.contains("battery") || n.contains("charger") || n.contains("ac") {
        SensorCategory::Battery
    } else if n.contains("wifi") || n.contains("phy") || n.contains("iwl") {
        SensorCategory::Network
    } else if matches!(
        n.as_str(),
        "acpitz"
            | "it87"
            | "nct6775"
            | "nct6776"
            | "nct6779"
            | "nct6791"
            | "nct6792"
            | "nct6793"
            | "nct6795"
            | "nct6796"
            | "nct6797"
            | "nct6798"
            | "f71882fg"
            | "w83627ehf"
            | "thinkpad"
            | "asus_wmi_sensors"
            | "dell_smm"
            | "hp_wmi"
            | "applesmc"
    ) {
        SensorCategory::Motherboard
    } else {
        SensorCategory::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorizes_chips() {
        assert_eq!(category_for("coretemp"), SensorCategory::Cpu);
        assert_eq!(category_for("k10temp"), SensorCategory::Cpu);
        assert_eq!(category_for("amdgpu"), SensorCategory::Gpu);
        assert_eq!(category_for("nvme"), SensorCategory::Storage);
        assert_eq!(category_for("nct6775"), SensorCategory::Motherboard);
        assert_eq!(category_for("weird_chip"), SensorCategory::Other);
    }
}
