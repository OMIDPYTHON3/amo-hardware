//! Power collector: power supplies, batteries, AC adapters and RAPL domains.

use crate::collectors::{read_metric_string, read_metric_u64, Ctx, EnergySample};
use crate::models::metric::{MeasurementType, Metric, Source, Unit};
use crate::models::power::{
    PowerCapDomainInfo, PowerCapReading, PowerInventory, PowerSupplyInfo, PowerSupplyKind,
    PowerSupplyReading, PowerTelemetry,
};
use std::time::Instant;

/// Collect static power hardware information.
pub fn collect_inventory(ctx: &Ctx) -> PowerInventory {
    let fs = ctx.fs;
    let supplies = fs
        .read_dir_opt(&fs.sys_path("class/power_supply"))
        .into_iter()
        .map(|dir| {
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            PowerSupplyInfo {
                kind: supply_kind(fs.read_trimmed(&dir.join("type")).as_deref()),
                manufacturer: fs.read_trimmed(&dir.join("manufacturer")),
                model: fs
                    .read_trimmed(&dir.join("model_name"))
                    .or_else(|| fs.read_trimmed(&dir.join("model"))),
                serial: fs.read_trimmed(&dir.join("serial_number")),
                technology: fs.read_trimmed(&dir.join("technology")),
                path: dir.display().to_string(),
                name,
            }
        })
        .collect();

    let domains = fs
        .read_dir_opt(&fs.sys_path("class/powercap"))
        .into_iter()
        .filter_map(|dir| {
            let name = fs.read_trimmed(&dir.join("name"))?;
            Some(PowerCapDomainInfo {
                name,
                path: dir.display().to_string(),
                constraint_0_name: fs.read_trimmed(&dir.join("constraint_0_name")),
                constraint_1_name: fs.read_trimmed(&dir.join("constraint_1_name")),
            })
        })
        .collect();

    PowerInventory { supplies, domains }
}

/// Collect live power telemetry.
pub fn collect_telemetry(ctx: &Ctx) -> PowerTelemetry {
    let fs = ctx.fs;
    let now = Instant::now();
    let supplies = fs
        .read_dir_opt(&fs.sys_path("class/power_supply"))
        .into_iter()
        .map(|dir| {
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let kind = supply_kind(fs.read_trimmed(&dir.join("type")).as_deref());
            let source = |file: &str| Source::sysfs(dir.join(file).display().to_string());
            PowerSupplyReading {
                status: fs.read_trimmed(&dir.join("status")),
                capacity: read_metric_u64(
                    fs,
                    &dir.join("capacity"),
                    Unit::Percent,
                    source("capacity"),
                )
                .map(|v| v as f64),
                health: read_metric_string(fs, &dir.join("health"), source("health")),
                cycles: read_metric_u64(
                    fs,
                    &dir.join("cycle_count"),
                    Unit::Count,
                    source("cycle_count"),
                ),
                voltage: read_metric_u64(
                    fs,
                    &dir.join("voltage_now"),
                    Unit::Volts,
                    source("voltage_now"),
                )
                .map(|uv| uv as f64 / 1_000_000.0),
                current: read_metric_u64(
                    fs,
                    &dir.join("current_now"),
                    Unit::Amperes,
                    source("current_now"),
                )
                .map(|ua| ua as f64 / 1_000_000.0),
                power: read_metric_u64(
                    fs,
                    &dir.join("power_now"),
                    Unit::Watts,
                    source("power_now"),
                )
                .map(|uw| uw as f64 / 1_000_000.0),
                energy_now: read_metric_u64(
                    fs,
                    &dir.join("energy_now"),
                    Unit::WattHours,
                    source("energy_now"),
                )
                .map(|uwh| uwh as f64 / 1_000_000.0),
                energy_full: read_metric_u64(
                    fs,
                    &dir.join("energy_full"),
                    Unit::WattHours,
                    source("energy_full"),
                )
                .map(|uwh| uwh as f64 / 1_000_000.0),
                energy_design: read_metric_u64(
                    fs,
                    &dir.join("energy_full_design"),
                    Unit::WattHours,
                    source("energy_full_design"),
                )
                .map(|uwh| uwh as f64 / 1_000_000.0),
                charge_now: read_metric_u64(
                    fs,
                    &dir.join("charge_now"),
                    Unit::AmpereHours,
                    source("charge_now"),
                )
                .map(|uah| uah as f64 / 1_000_000.0),
                charge_full: read_metric_u64(
                    fs,
                    &dir.join("charge_full"),
                    Unit::AmpereHours,
                    source("charge_full"),
                )
                .map(|uah| uah as f64 / 1_000_000.0),
                temperature: read_metric_u64(fs, &dir.join("temp"), Unit::Celsius, source("temp"))
                    .map(|tenths| tenths as f64 / 10.0),
                online: match fs.read_trimmed(&dir.join("online")).as_deref() {
                    Some("1") => Metric::supported(true, Unit::State, source("online")),
                    Some("0") => Metric::supported(false, Unit::State, source("online")),
                    _ => Metric::unsupported(Unit::State, source("online")),
                },
                name,
                kind,
            }
        })
        .collect();

    let domains = fs
        .read_dir_opt(&fs.sys_path("class/powercap"))
        .into_iter()
        .filter_map(|dir| {
            let name = fs.read_trimmed(&dir.join("name"))?;
            let energy = read_metric_u64(
                fs,
                &dir.join("energy_uj"),
                Unit::Joules,
                Source::sysfs(dir.join("energy_uj").display().to_string()),
            )
            .with_measurement(MeasurementType::Counter);
            let max_energy_range = read_metric_u64(
                fs,
                &dir.join("max_energy_range_uj"),
                Unit::Joules,
                Source::sysfs(dir.join("max_energy_range_uj").display().to_string()),
            );
            let power = match energy.value {
                Some(value) => {
                    let prev = ctx.state.energy(&name);
                    ctx.state.set_energy(
                        &name,
                        EnergySample {
                            energy_uj: value,
                            at: now,
                        },
                    );
                    match prev {
                        Some(prev) => {
                            let elapsed = now.duration_since(prev.at).as_secs_f64();
                            let max = max_energy_range.value.unwrap_or(u64::MAX);
                            let delta = if value >= prev.energy_uj {
                                value - prev.energy_uj
                            } else {
                                max.saturating_sub(prev.energy_uj).saturating_add(value)
                            };
                            if elapsed > 0.0 {
                                Metric::supported(
                                    delta as f64 / 1_000_000.0 / elapsed,
                                    Unit::Watts,
                                    Source::derived("powercap energy delta"),
                                )
                                .with_measurement(MeasurementType::Rate)
                            } else {
                                Metric::unavailable(
                                    Unit::Watts,
                                    Source::derived("powercap energy delta"),
                                )
                            }
                        }
                        None => Metric::unavailable(
                            Unit::Watts,
                            Source::derived("powercap energy delta"),
                        ),
                    }
                }
                None => Metric::unsupported(Unit::Watts, Source::derived("powercap energy delta")),
            };
            let limit = |n: u32| {
                read_metric_u64(
                    fs,
                    &dir.join(format!("constraint_{n}_power_limit_uw")),
                    Unit::Watts,
                    Source::sysfs(
                        dir.join(format!("constraint_{n}_power_limit_uw"))
                            .display()
                            .to_string(),
                    ),
                )
                .map(|uw| uw as f64 / 1_000_000.0)
            };
            let max_limit_0 = read_metric_u64(
                fs,
                &dir.join("constraint_0_max_power_uw"),
                Unit::Watts,
                Source::sysfs(dir.join("constraint_0_max_power_uw").display().to_string()),
            )
            .map(|uw| uw as f64 / 1_000_000.0);
            Some(PowerCapReading {
                name,
                energy,
                max_energy_range,
                power,
                limit_0: limit(0),
                limit_1: limit(1),
                max_limit_0,
            })
        })
        .collect();

    PowerTelemetry { supplies, domains }
}

fn supply_kind(kind: Option<&str>) -> PowerSupplyKind {
    match kind.unwrap_or_default().to_ascii_lowercase().as_str() {
        "battery" => PowerSupplyKind::Battery,
        "mains" => PowerSupplyKind::Ac,
        "usb" | "usb_c" => PowerSupplyKind::Usb,
        "wireless" => PowerSupplyKind::Wireless,
        "ups" => PowerSupplyKind::Ac,
        _ => PowerSupplyKind::Other,
    }
}

/// Read `voltage_now`-style sysfs values as micro-units.
pub fn micro_to_base(v: u64) -> f64 {
    v as f64 / 1_000_000.0
}
