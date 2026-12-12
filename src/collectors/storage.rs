//! Storage collector: block devices, NVMe controllers, partitions, mounts,
//! I/O counters and read-only SMART health.

use crate::collectors::{read_metric_u64, Ctx, IoCounters};
use crate::models::ids::StorageKind;
use crate::models::metric::{MeasurementType, Metric, Source, Unit};
use crate::models::storage::{
    MountUsage, NvmeController, SmartHealth, StorageDevice, StorageInventory, StorageTelemetry,
};
use crate::nvme::{self, NvmeSmart};
use crate::util::parsers::parse_u64;
use std::collections::BTreeMap;
use std::path::Path;

/// Collect static storage information.
pub fn collect_inventory(ctx: &Ctx) -> StorageInventory {
    let fs = ctx.fs;
    let mounts = read_mounts(ctx);
    let mount_map = mount_map(&mounts);

    let devices = fs
        .read_dir_opt(&fs.sys_path("block"))
        .into_iter()
        .filter_map(|dir| {
            let name = dir.file_name()?.to_str()?.to_string();
            Some(device_info(ctx, &dir, name, &mount_map))
        })
        .collect();

    let mount_usages = mounts
        .iter()
        .filter(|m| !is_pseudo_fs(&m.fs_type))
        .map(|m| mount_usage(ctx, m))
        .collect();

    StorageInventory {
        devices,
        mounts: mount_usages,
    }
}

/// Collect live storage telemetry.
pub fn collect_telemetry(ctx: &Ctx) -> Vec<StorageTelemetry> {
    let fs = ctx.fs;
    let mut out = Vec::new();
    for dir in fs.read_dir_opt(&fs.sys_path("block")) {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            continue;
        };
        let Some(stat) = read_io_stat(ctx, &dir.join("stat")) else {
            continue;
        };
        let now = IoCounters {
            read_ios: stat[0],
            read_sectors: stat[2],
            read_ticks: stat[3],
            write_ios: stat[4],
            write_sectors: stat[6],
            write_ticks: stat[7],
            io_ticks: stat[9],
            at: std::time::Instant::now(),
        };
        let prev = ctx.state.storage_io(&name);
        ctx.state.set_storage_io(&name, now);

        let elapsed = prev
            .map(|p| now.at.duration_since(p.at).as_secs_f64())
            .unwrap_or(0.0);
        let rate = |cur: u64, prev: Option<u64>, unit: Unit| -> Metric<f64> {
            match prev {
                Some(p) if elapsed > 0.0 => crate::collectors::counter_rate(p, cur, elapsed)
                    .map(|v| {
                        Metric::supported(v, unit, Source::derived("counter delta"))
                            .with_measurement(MeasurementType::Rate)
                    })
                    .unwrap_or_else(|| Metric::unavailable(unit, Source::derived("counter delta"))),
                _ => Metric::unavailable(unit, Source::derived("counter delta")),
            }
        };
        let read_iops = rate(now.read_ios, prev.map(|p| p.read_ios), Unit::Count);
        let write_iops = rate(now.write_ios, prev.map(|p| p.write_ios), Unit::Count);
        let read_bps = rate(
            now.read_sectors.saturating_mul(512),
            prev.map(|p| p.read_sectors.saturating_mul(512)),
            Unit::BytesPerSecond,
        );
        let write_bps = rate(
            now.write_sectors.saturating_mul(512),
            prev.map(|p| p.write_sectors.saturating_mul(512)),
            Unit::BytesPerSecond,
        );
        let utilization = match prev {
            Some(p) if elapsed > 0.0 => {
                let delta = now.io_ticks.saturating_sub(p.io_ticks) as f64;
                Metric::supported(
                    (delta / (elapsed * 1000.0) * 100.0).clamp(0.0, 100.0),
                    Unit::Percent,
                    Source::derived("io_ticks delta"),
                )
            }
            _ => Metric::unavailable(Unit::Percent, Source::derived("io_ticks delta")),
        };

        let latency = |ticks: u64, ios: u64| -> Metric<f64> {
            if ios > 0 {
                Metric::supported(
                    ticks as f64 / ios as f64,
                    Unit::Milliseconds,
                    Source::derived("ticks / ios"),
                )
                .with_measurement(MeasurementType::Latency)
            } else {
                Metric::unsupported(Unit::Milliseconds, Source::derived("ticks / ios"))
            }
        };

        // SMART is a comparatively expensive privileged command; it is sampled
        // once during inventory discovery, not on every telemetry tick.
        let temp = device_temperature(ctx, &dir).unwrap_or_else(|| {
            Metric::unsupported(
                Unit::Celsius,
                Source::sysfs(dir.join("device/hwmon").display().to_string()),
            )
        });
        out.push(StorageTelemetry {
            name: name.clone(),
            read_bytes: Metric::supported(
                now.read_sectors.saturating_mul(512),
                Unit::Bytes,
                Source::sysfs(dir.join("stat").display().to_string()),
            )
            .with_measurement(MeasurementType::Counter),
            write_bytes: Metric::supported(
                now.write_sectors.saturating_mul(512),
                Unit::Bytes,
                Source::sysfs(dir.join("stat").display().to_string()),
            )
            .with_measurement(MeasurementType::Counter),
            read_iops,
            write_iops,
            read_throughput: read_bps,
            write_throughput: write_bps,
            read_latency: latency(now.read_ticks, now.read_ios),
            write_latency: latency(now.write_ticks, now.write_ios),
            utilization,
            temperature: temp,
            wear: Metric::unsupported(
                Unit::Percent,
                Source::derived("SMART is sampled by inventory discovery"),
            ),
            power_on_hours: Metric::unsupported(
                Unit::Count,
                Source::derived("SMART is sampled by inventory discovery"),
            ),
        });
    }
    out
}

fn device_info(
    ctx: &Ctx,
    dir: &Path,
    name: String,
    mount_map: &BTreeMap<String, Vec<String>>,
) -> StorageDevice {
    let fs = ctx.fs;
    let dev = dir.join("device");
    let capacity = read_metric_u64(
        fs,
        &dir.join("size"),
        Unit::Bytes,
        Source::sysfs(dir.join("size").display().to_string()),
    )
    .map(|sectors| sectors.saturating_mul(512));
    let rotational = fs.read_u64(&dir.join("queue/rotational"));
    let removable = fs.read_u64(&dir.join("removable")).unwrap_or(0) != 0;
    let interface = interface_of(ctx, dir);
    let kind = classify(&name, rotational, interface.as_deref());
    let virtual_device = matches!(kind, StorageKind::Virtual);
    let partitions = fs
        .read_dir_opt(dir)
        .into_iter()
        .filter_map(|p| p.file_name()?.to_str().map(str::to_string))
        .filter(|n| {
            n.starts_with(&name)
                && n.len() > name.len()
                && n[name.len()..]
                    .trim_start_matches('p')
                    .chars()
                    .all(|c| c.is_ascii_digit())
        })
        .collect();
    let mut mount_points = mount_map.get(&name).cloned().unwrap_or_default();
    for part in &partitions {
        if let Some(points) = mount_map.get(part) {
            mount_points.extend(points.iter().cloned());
        }
    }
    let nvme = nvme_controller_name(&name).and_then(|c| nvme_controller(ctx, &c));
    let smart = smart_health(ctx, &name, nvme_controller_name(&name));

    StorageDevice {
        path: dir.display().to_string(),
        name,
        kind,
        virtual_device,
        removable,
        vendor: fs.read_trimmed(&dev.join("vendor")),
        model: fs.read_trimmed(&dev.join("model")),
        firmware: fs.read_trimmed(&dev.join("rev")),
        serial: fs
            .read_trimmed(&dev.join("serial"))
            .or_else(|| fs.read_trimmed(&dir.join("serial")))
            .or_else(|| fs.read_trimmed(&dev.join("wwid"))),
        capacity,
        logical_block_size: fs.read_u64(&dir.join("queue/logical_block_size")),
        physical_block_size: fs.read_u64(&dir.join("queue/physical_block_size")),
        interface,
        driver: fs.driver_name(&dev).or_else(|| fs.driver_name(dir)),
        nvme,
        partitions,
        mount_points,
        smart,
    }
}

fn classify(name: &str, rotational: Option<u64>, interface: Option<&str>) -> StorageKind {
    if name.starts_with("nvme") || interface == Some("nvme") {
        return StorageKind::Nvme;
    }
    if name.starts_with("mmcblk") {
        return StorageKind::Mmc;
    }
    if name.starts_with("sr") {
        return StorageKind::Optical;
    }
    if name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("dm-")
        || name.starts_with("md")
    {
        return StorageKind::Virtual;
    }
    if interface == Some("usb") {
        return StorageKind::Usb;
    }
    match rotational {
        Some(0) => StorageKind::Ssd,
        Some(_) => StorageKind::Hdd,
        None => StorageKind::Unknown,
    }
}

fn interface_of(ctx: &Ctx, dir: &Path) -> Option<String> {
    let fs = ctx.fs;
    let device = fs.resolve_link(&dir.join("device"))?;
    let s = device.to_string_lossy();
    let name = |v: &str| Some(v.to_string());
    if s.contains("/usb") {
        name("usb")
    } else if s.contains("nvme") {
        name("nvme")
    } else if s.contains("/mmc") || s.contains("/sdhci") {
        name("mmc")
    } else if s.contains("/ata") || s.contains("sata") {
        name("sata")
    } else if s.contains("virtio") {
        name("virtio")
    } else if s.contains("scsi") {
        name("scsi")
    } else {
        fs.driver_name(&dir.join("device"))
    }
}

fn nvme_controller_name(block: &str) -> Option<String> {
    if !block.starts_with("nvme") {
        return None;
    }
    block.rsplit_once('n').map(|(c, _)| c.to_string())
}

fn nvme_controller(ctx: &Ctx, controller: &str) -> Option<NvmeController> {
    let fs = ctx.fs;
    let dir = fs.sys_path(format!("class/nvme/{controller}"));
    if !dir.exists() {
        return None;
    }
    Some(NvmeController {
        name: controller.to_string(),
        model: fs.read_trimmed(&dir.join("model")),
        serial: fs.read_trimmed(&dir.join("serial")),
        firmware: fs.read_trimmed(&dir.join("firmware_rev")),
        state: fs.read_trimmed(&dir.join("state")),
        transport: fs.read_trimmed(&dir.join("transport")),
        address: fs.read_trimmed(&dir.join("address")),
        queue_count: fs.read_u64(&dir.join("queue_count")),
        numa_node: fs.read_u64(&dir.join("numa_node")),
        subsysnqn: fs.read_trimmed(&dir.join("subsysnqn")),
    })
}

fn smart_health(ctx: &Ctx, name: &str, nvme_controller: Option<String>) -> SmartHealth {
    let fs = ctx.fs;
    if let Some(controller) = nvme_controller {
        if fs.access().allow_device_io {
            let dev = fs.dev_path(&controller);
            match nvme::read_smart(&dev) {
                Ok(smart) => return nvme_smart_health(ctx, name, &smart, &dev),
                Err(e) => {
                    let source =
                        Source::ioctl(dev.display().to_string(), "NVMe SMART log page 0x02");
                    let mut health = SmartHealth::empty();
                    health.temperature = Metric::from_io_error(&e, Unit::Celsius, source.clone());
                    health.wear = Metric::from_io_error(&e, Unit::Percent, source.clone());
                    health.power_on_hours = Metric::from_io_error(&e, Unit::Count, source.clone());
                    health.health = Metric::from_io_error(&e, Unit::State, source.clone());
                    health.source = source;
                    return health;
                }
            }
        }
    }
    smartctl_health(ctx, name).unwrap_or_else(SmartHealth::empty)
}

fn nvme_smart_health(ctx: &Ctx, name: &str, smart: &NvmeSmart, dev: &Path) -> SmartHealth {
    let source = Source::ioctl(dev.display().to_string(), "NVMe SMART log page 0x02");
    let temp = smart
        .temperature_c
        .map(|t| Metric::supported(t, Unit::Celsius, source.clone()))
        .unwrap_or_else(|| Metric::unsupported(Unit::Celsius, source.clone()));
    let health = SmartHealth {
        available: true,
        health: Metric::supported(smart.health().to_string(), Unit::State, source.clone()),
        temperature: temp,
        wear: Metric::supported(smart.percentage_used, Unit::Percent, source.clone()),
        power_on_hours: Metric::supported(
            nvme::u128_to_u64(smart.power_on_hours),
            Unit::Count,
            source.clone(),
        ),
        power_cycles: Metric::supported(
            nvme::u128_to_u64(smart.power_cycles),
            Unit::Count,
            source.clone(),
        ),
        unsafe_shutdowns: Metric::supported(
            nvme::u128_to_u64(smart.unsafe_shutdowns),
            Unit::Count,
            source.clone(),
        ),
        media_errors: Metric::supported(
            nvme::u128_to_u64(smart.media_errors),
            Unit::Count,
            source.clone(),
        ),
        error_log_entries: Metric::supported(
            nvme::u128_to_u64(smart.error_log_entries),
            Unit::Count,
            source.clone(),
        ),
        data_read: Metric::supported(smart.data_read_bytes(), Unit::Bytes, source.clone())
            .with_measurement(MeasurementType::Total),
        data_written: Metric::supported(smart.data_written_bytes(), Unit::Bytes, source.clone())
            .with_measurement(MeasurementType::Total),
        available_spare: Metric::supported(smart.available_spare, Unit::Percent, source.clone()),
        critical_warning: Metric::supported(
            smart.critical_warning as u64,
            Unit::Count,
            source.clone(),
        ),
        source,
    };
    let _ = (ctx, name);
    health
}

/// Subset of `smartctl -a` text output that the engine understands.
#[derive(Debug, Default, Clone, PartialEq)]
struct SmartctlText {
    health: Option<String>,
    temperature_c: Option<f64>,
    power_on_hours: Option<u64>,
    wear_percent: Option<f64>,
    media_errors: Option<u64>,
}

/// First number of a string (`12,345 [632 GB]` -> `12345`).
fn first_number(s: &str) -> Option<f64> {
    let token: String = s
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .filter(|c| *c != ',')
        .collect();
    token.parse().ok()
}

/// Parse the relevant lines of `smartctl -a` (ATA, SCSI and NVMe text modes).
fn parse_smartctl_text(text: &str) -> SmartctlText {
    let mut out = SmartctlText::default();
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l
            .strip_prefix("SMART overall-health self-assessment test result:")
            .or_else(|| l.strip_prefix("SMART Health Status:"))
        {
            let v = rest.trim();
            if !v.is_empty() {
                out.health = Some(v.to_string());
            }
            continue;
        }
        if let Some(rest) = l.strip_prefix("Temperature:") {
            out.temperature_c = out.temperature_c.or_else(|| first_number(rest));
            continue;
        }
        if let Some(rest) = l.strip_prefix("Current Drive Temperature:") {
            out.temperature_c = out.temperature_c.or_else(|| first_number(rest));
            continue;
        }
        if let Some(rest) = l.strip_prefix("Power On Hours:") {
            out.power_on_hours = out
                .power_on_hours
                .or_else(|| first_number(rest).map(|v| v as u64));
            continue;
        }
        if let Some(rest) = l.strip_prefix("Percentage Used:") {
            out.wear_percent = out.wear_percent.or_else(|| first_number(rest));
            continue;
        }
        if let Some(rest) = l.strip_prefix("Media and Data Integrity Errors:") {
            out.media_errors = out
                .media_errors
                .or_else(|| first_number(rest).map(|v| v as u64));
            continue;
        }

        // ATA attribute table:
        // ID# ATTRIBUTE_NAME FLAG VALUE WORST THRESH TYPE UPDATED WHEN_FAILED RAW_VALUE
        let fields: Vec<&str> = l.split_whitespace().collect();
        let Some(id) = fields.first().and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        if fields.len() < 10 {
            continue;
        }
        let name = fields[1];
        let normalized = fields[3].parse::<f64>().ok();
        let raw = fields[9];
        match id {
            9 if name.starts_with("Power_On_Hours") => {
                out.power_on_hours = out.power_on_hours.or_else(|| raw.parse().ok());
            }
            190 | 194 if name.starts_with("Temperature") => {
                out.temperature_c = out.temperature_c.or_else(|| raw.parse().ok());
            }
            177 if name.starts_with("Wear_Leveling") => {
                out.wear_percent = out
                    .wear_percent
                    .or_else(|| normalized.map(|v| (100.0 - v).max(0.0)));
            }
            231 if name.starts_with("SSD_Life_Left") => {
                out.wear_percent = out
                    .wear_percent
                    .or_else(|| normalized.map(|v| (100.0 - v).max(0.0)));
            }
            233 if name.starts_with("Media_Wearout") => {
                out.wear_percent = out
                    .wear_percent
                    .or_else(|| normalized.map(|v| (100.0 - v).max(0.0)));
            }
            _ => {}
        }
    }
    out
}

/// Optional `smartctl` fallback for ATA/SATA/USB devices (text output only).
fn smartctl_health(ctx: &Ctx, name: &str) -> Option<SmartHealth> {
    if !ctx.tools.is_enabled() || !ctx.fs.roots().is_system() {
        return None;
    }
    let tool_path = ctx.tools.find(crate::exec::Tool::Smartctl)?;
    let dev = format!("/dev/{name}");
    let output = ctx
        .tools
        .run(crate::exec::Tool::Smartctl, &["-a", &dev])
        .ok()?;
    let parsed = parse_smartctl_text(&output);
    let source = Source::external(
        tool_path.display().to_string(),
        format!("smartctl -a {dev}"),
    );
    let mut health = SmartHealth::empty();
    health.available = true;
    health.source = source.clone();
    health.health = match parsed.health {
        Some(v) => Metric::supported(v, Unit::State, source.clone()),
        None => Metric::unsupported(Unit::State, source.clone()),
    };
    health.temperature = parsed
        .temperature_c
        .map(|t| Metric::supported(t, Unit::Celsius, source.clone()))
        .unwrap_or_else(|| Metric::unsupported(Unit::Celsius, source.clone()));
    health.power_on_hours = parsed
        .power_on_hours
        .map(|h| Metric::supported(h, Unit::Count, source.clone()))
        .unwrap_or_else(|| Metric::unsupported(Unit::Count, source.clone()));
    health.wear = parsed
        .wear_percent
        .map(|w| Metric::supported(w, Unit::Percent, source.clone()))
        .unwrap_or_else(|| Metric::unsupported(Unit::Percent, source.clone()));
    health.media_errors = parsed
        .media_errors
        .map(|m| Metric::supported(m, Unit::Count, source.clone()))
        .unwrap_or_else(|| Metric::unsupported(Unit::Count, source.clone()));
    Some(health)
}

fn device_temperature(ctx: &Ctx, dir: &Path) -> Option<Metric<f64>> {
    let fs = ctx.fs;
    for hwmon in fs.read_dir_opt(&dir.join("device/hwmon")) {
        for input in ["temp1_input", "temp2_input"] {
            if let Some(raw) = fs.read_f64(&hwmon.join(input)) {
                return Some(Metric::supported(
                    raw / 1000.0,
                    Unit::Celsius,
                    Source::sysfs(hwmon.join(input).display().to_string()),
                ));
            }
        }
    }
    None
}

fn read_io_stat(ctx: &Ctx, path: &Path) -> Option<[u64; 11]> {
    let text = ctx.fs.read_string_opt(path)?;
    let values: Vec<u64> = text.split_whitespace().filter_map(parse_u64).collect();
    if values.len() < 11 {
        return None;
    }
    let mut out = [0u64; 11];
    out.copy_from_slice(&values[..11]);
    Some(out)
}

/// A mounted filesystem entry.
#[derive(Debug, Clone, PartialEq)]
pub struct MountEntry {
    /// Device or pseudo-device.
    pub device: Option<String>,
    /// Mount point.
    pub mount_point: String,
    /// Filesystem type.
    pub fs_type: String,
}

/// Parse `/proc/mounts`.
pub fn read_mounts(ctx: &Ctx) -> Vec<MountEntry> {
    ctx.fs
        .read_string_opt(&ctx.fs.proc_path("mounts"))
        .map(|text| parse_mounts(&text))
        .unwrap_or_default()
}

/// Parse mount table lines (octal escapes decoded).
pub fn parse_mounts(text: &str) -> Vec<MountEntry> {
    text.lines()
        .filter_map(|line| {
            let mut it = line.split_whitespace();
            let device = it.next()?;
            let mount_point = it.next()?;
            let fs_type = it.next()?;
            Some(MountEntry {
                device: if device == "none" {
                    None
                } else {
                    Some(unescape_mount(device))
                },
                mount_point: unescape_mount(mount_point),
                fs_type: fs_type.to_string(),
            })
        })
        .collect()
}

fn unescape_mount(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let oct: String = chars.by_ref().take(3).collect();
            if let Ok(v) = u8::from_str_radix(&oct, 8) {
                out.push(v as char);
                continue;
            }
            out.push('\\');
            out.push_str(&oct);
        } else {
            out.push(c);
        }
    }
    out
}

fn is_pseudo_fs(fs: &str) -> bool {
    matches!(
        fs,
        "proc"
            | "sysfs"
            | "devtmpfs"
            | "devpts"
            | "cgroup"
            | "cgroup2"
            | "pstore"
            | "securityfs"
            | "debugfs"
            | "tracefs"
            | "configfs"
            | "fusectl"
            | "bpf"
            | "mqueue"
            | "hugetlbfs"
            | "binfmt_misc"
            | "autofs"
            | "rpc_pipefs"
            | "nsfs"
            | "squashfs"
    )
}

fn mount_map(mounts: &[MountEntry]) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for m in mounts {
        let Some(dev) = &m.device else { continue };
        let base = dev.rsplit('/').next().unwrap_or(dev);
        map.entry(base.to_string())
            .or_default()
            .push(m.mount_point.clone());
    }
    map
}

fn mount_usage(ctx: &Ctx, mount: &MountEntry) -> MountUsage {
    let source = Source::procfs("/proc/mounts");
    let (total, available, used) = if ctx.fs.roots().is_system() {
        match ctx.fs.statvfs(Path::new(&mount.mount_point)) {
            Ok(stats) => (
                Metric::supported(stats.total, Unit::Bytes, source.clone()),
                Metric::supported(stats.available, Unit::Bytes, source.clone()),
                Metric::supported(
                    stats.total.saturating_sub(stats.available),
                    Unit::Bytes,
                    source.clone(),
                ),
            ),
            Err(e) => (
                Metric::from_io_error(&e, Unit::Bytes, source.clone()),
                Metric::from_io_error(&e, Unit::Bytes, source.clone()),
                Metric::from_io_error(&e, Unit::Bytes, source.clone()),
            ),
        }
    } else {
        (
            Metric::unsupported(Unit::Bytes, source.clone()),
            Metric::unsupported(Unit::Bytes, source.clone()),
            Metric::unsupported(Unit::Bytes, source.clone()),
        )
    };
    MountUsage {
        device: mount.device.clone(),
        mount_point: mount.mount_point.clone(),
        fs_type: mount.fs_type.clone(),
        total,
        available,
        used,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mounts_with_escapes() {
        let text = "/dev/sda1 / ext4 rw,relatime 0 0\nproc /proc proc rw 0 0\n/dev/sdb1 /media/My\\040Disk vfat rw 0 0\n";
        let mounts = parse_mounts(text);
        assert_eq!(mounts.len(), 3);
        assert_eq!(mounts[1].mount_point, "/proc");
        assert_eq!(mounts[2].mount_point, "/media/My Disk");
        assert!(is_pseudo_fs("proc"));
        assert!(!is_pseudo_fs("ext4"));
    }

    #[test]
    fn classifies_devices() {
        assert_eq!(
            classify("nvme0n1", Some(0), Some("nvme")),
            StorageKind::Nvme
        );
        assert_eq!(classify("sda", Some(1), Some("sata")), StorageKind::Hdd);
        assert_eq!(classify("sdb", Some(0), Some("usb")), StorageKind::Usb);
        assert_eq!(classify("mmcblk0", None, Some("mmc")), StorageKind::Mmc);
        assert_eq!(classify("loop0", None, None), StorageKind::Virtual);
        assert_eq!(classify("sr0", None, None), StorageKind::Optical);
        assert_eq!(classify("sdc", Some(0), Some("scsi")), StorageKind::Ssd);
    }

    #[test]
    fn parses_smartctl_ata_text() {
        let text = "SMART overall-health self-assessment test result: PASSED\n\
194 Temperature_Celsius 0x0022 066 045 000 Old_age Always - 34\n\
  9 Power_On_Hours 0x0032 095 095 000 Old_age Always - 4321\n\
177 Wear_Leveling_Count 0x0013 090 090 005 Pre-fail Always - 120\n";
        let p = parse_smartctl_text(text);
        assert_eq!(p.health.as_deref(), Some("PASSED"));
        assert_eq!(p.temperature_c, Some(34.0));
        assert_eq!(p.power_on_hours, Some(4321));
        assert_eq!(p.wear_percent, Some(10.0));
    }

    #[test]
    fn parses_smartctl_nvme_text() {
        let text = "SMART overall-health self-assessment test result: PASSED\n\
Temperature:                        42 Celsius\n\
Available Spare:                    100%\n\
Percentage Used:                    7%\n\
Power On Hours:                     12,345\n\
Media and Data Integrity Errors:    2\n";
        let p = parse_smartctl_text(text);
        assert_eq!(p.health.as_deref(), Some("PASSED"));
        assert_eq!(p.temperature_c, Some(42.0));
        assert_eq!(p.power_on_hours, Some(12345));
        assert_eq!(p.wear_percent, Some(7.0));
        assert_eq!(p.media_errors, Some(2));
    }

    #[test]
    fn nvme_controller_extraction() {
        assert_eq!(nvme_controller_name("nvme0n1").as_deref(), Some("nvme0"));
        assert_eq!(nvme_controller_name("sda"), None);
    }

    #[test]
    fn mount_device_mapping() {
        let mounts = parse_mounts("/dev/sda1 / ext4 rw 0 0\n/dev/nvme0n1p2 /home xfs rw 0 0\n");
        let map = mount_map(&mounts);
        assert_eq!(map.get("sda1").map(Vec::len), Some(1));
        assert_eq!(map.get("nvme0n1p2").map(Vec::len), Some(1));
    }
}
