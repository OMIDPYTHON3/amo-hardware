//! Memory collector: `/proc/meminfo`, NUMA memory, SMBIOS DIMMs and EDAC.

use crate::collectors::Ctx;
use crate::models::memory::{MemoryInventory, MemoryModule, MemoryTelemetry, NumaMemory};
use crate::models::metric::{Metric, Source, Unit};
use crate::util::parsers::parse_meminfo_bytes;
use std::collections::BTreeMap;

/// Collect static memory information.
pub fn collect_inventory(ctx: &Ctx) -> MemoryInventory {
    let fs = ctx.fs;
    let meminfo = read_meminfo(ctx);
    let total = mem_metric(&meminfo, "MemTotal");
    let swap_total = mem_metric(&meminfo, "SwapTotal");

    let smbios = crate::smbios::parse(fs);
    let mut modules: Vec<MemoryModule> = smbios
        .as_ref()
        .map(|info| {
            info.memory_devices
                .iter()
                .filter(|d| d.size_bytes > 0)
                .map(|d| {
                    let source = Source::smbios(format!(
                        "Memory Device {}",
                        d.locator.as_deref().unwrap_or("?")
                    ));
                    MemoryModule {
                        locator: d.locator.clone(),
                        bank: d.bank.clone(),
                        manufacturer: d.manufacturer.clone(),
                        part_number: d.part_number.clone(),
                        serial: d.serial.clone(),
                        size: Metric::supported(d.size_bytes, Unit::Bytes, source.clone()),
                        speed: opt_metric_bytes(
                            d.configured_speed_mts.or(d.speed_mts),
                            source.clone(),
                        ),
                        rated_speed: opt_metric_bytes(d.speed_mts, source.clone()),
                        memory_type: d.memory_type.clone(),
                        form_factor: d.form_factor.clone(),
                        rank: d.rank,
                        voltage: d
                            .voltage
                            .map(|v| Metric::supported(v, Unit::Volts, source.clone()))
                            .unwrap_or_else(|| Metric::unsupported(Unit::Volts, source.clone())),
                        source,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    if modules.is_empty() {
        modules = edac_modules(ctx);
    }

    let memory_type = dominant_memory_type(&modules);
    let error_correction = smbios.as_ref().and_then(|s| s.error_correction.clone());

    let numa = fs
        .read_dir_opt(&fs.sys_path("devices/system/node"))
        .into_iter()
        .filter_map(|dir| {
            let node = dir
                .file_name()?
                .to_str()?
                .strip_prefix("node")?
                .parse::<u32>()
                .ok()?;
            let text = fs.read_string_opt(&dir.join("meminfo"))?;
            let get = |key: &str| -> Metric<u64> {
                text.lines()
                    .find_map(|l| {
                        l.split_once(key).and_then(|(_, rest)| {
                            parse_meminfo_bytes(
                                rest.trim_start_matches(|c: char| c == ':' || c.is_whitespace()),
                            )
                        })
                    })
                    .map(|v| {
                        Metric::supported(
                            v,
                            Unit::Bytes,
                            Source::sysfs(dir.join("meminfo").display().to_string()),
                        )
                    })
                    .unwrap_or_else(|| {
                        Metric::unsupported(
                            Unit::Bytes,
                            Source::sysfs(dir.join("meminfo").display().to_string()),
                        )
                    })
            };
            Some(NumaMemory {
                node,
                total: get("MemTotal"),
                free: get("MemFree"),
            })
        })
        .collect();

    MemoryInventory {
        total,
        modules,
        memory_type,
        error_correction,
        channels: None,
        numa,
        swap_total,
    }
}

/// Collect live memory telemetry.
pub fn collect_telemetry(ctx: &Ctx) -> MemoryTelemetry {
    let meminfo = read_meminfo(ctx);
    let sys = system_memory_fallback(ctx);

    let from_sys = |which: fn(&SystemMemory) -> u64| sys.as_ref().map(which);
    let with_sys = |key: &str, fallback: Option<u64>| -> Metric<u64> {
        match meminfo.values.get(key).copied().or(fallback) {
            Some(v) => Metric::supported(v, Unit::Bytes, Source::procfs("/proc/meminfo")),
            None => mem_metric(&meminfo, key),
        }
    };

    let total = with_sys("MemTotal", from_sys(|s| s.total));
    let available = with_sys("MemAvailable", from_sys(|s| s.available));
    let free = with_sys("MemFree", from_sys(|s| s.free));
    let used = match (total.value, available.value) {
        (Some(total), Some(available)) => Metric::supported(
            total.saturating_sub(available),
            Unit::Bytes,
            Source::derived("MemTotal - MemAvailable"),
        ),
        _ => Metric::unavailable(Unit::Bytes, Source::derived("MemTotal - MemAvailable")),
    };
    let buffers = mem_metric(&meminfo, "Buffers");
    let cached = mem_metric(&meminfo, "Cached");
    let shared = mem_metric(&meminfo, "Shmem");
    let slab = mem_metric(&meminfo, "Slab");
    let dirty = mem_metric(&meminfo, "Dirty");
    let swap_total = with_sys("SwapTotal", from_sys(|s| s.swap_total));
    let swap_free = with_sys("SwapFree", from_sys(|s| s.swap_free));
    let swap_used = match (swap_total.value, swap_free.value) {
        (Some(total), Some(free)) => Metric::supported(
            total.saturating_sub(free),
            Unit::Bytes,
            Source::derived("SwapTotal - SwapFree"),
        ),
        _ => Metric::unavailable(Unit::Bytes, Source::derived("SwapTotal - SwapFree")),
    };
    let committed = mem_metric(&meminfo, "Committed_AS");

    MemoryTelemetry {
        total,
        used,
        available,
        free,
        buffers,
        cached,
        shared,
        slab,
        dirty,
        swap_total,
        swap_used,
        swap_free,
        committed,
    }
}

/// Raw `/proc/meminfo` contents plus the error that prevented reading it.
struct Meminfo {
    values: BTreeMap<String, u64>,
    error: Option<std::io::Error>,
}

/// Build a byte metric from meminfo, preserving permission errors.
fn mem_metric(meminfo: &Meminfo, key: &str) -> Metric<u64> {
    let source = Source::procfs("/proc/meminfo");
    match meminfo.values.get(key) {
        Some(v) => Metric::supported(*v, Unit::Bytes, source),
        None => match &meminfo.error {
            Some(e) => Metric::from_io_error(e, Unit::Bytes, source),
            None => Metric::unsupported(Unit::Bytes, source),
        },
    }
}

fn opt_metric_bytes(value: Option<u64>, source: Source) -> Metric<u64> {
    match value {
        Some(v) => Metric::supported(v, Unit::Megahertz, source),
        None => Metric::unsupported(Unit::Megahertz, source),
    }
}

fn dominant_memory_type(modules: &[MemoryModule]) -> Option<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for m in modules {
        if let Some(t) = &m.memory_type {
            *counts.entry(t.as_str()).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(t, _)| t.to_string())
}

fn read_meminfo(ctx: &Ctx) -> Meminfo {
    let mut values = BTreeMap::new();
    let mut error = None;
    match ctx.fs.read_string(&ctx.fs.proc_path("meminfo")) {
        Ok(text) => {
            for line in text.lines() {
                if let Some((key, value)) = line.split_once(':') {
                    if let Some(bytes) = parse_meminfo_bytes(value) {
                        values.insert(key.trim().to_string(), bytes);
                    }
                }
            }
        }
        Err(e) => error = Some(e),
    }
    if values.is_empty() {
        if let Some(fallback) = procfs_meminfo(ctx) {
            values = fallback;
            error = None;
        }
    }
    Meminfo { values, error }
}

/// Secondary backend: the `procfs` crate parses `/proc/meminfo` with its own
/// hardened parser. Used only on the real system and only when the native
/// parser could not read the file.
#[cfg(feature = "procfs-backend")]
fn procfs_meminfo(ctx: &Ctx) -> Option<BTreeMap<String, u64>> {
    use procfs::Current;
    if !ctx.fs.roots().is_system() {
        return None;
    }
    let info = procfs::Meminfo::current().ok()?;
    let mut map = BTreeMap::new();
    let mut put = |key: &str, kib: u64| {
        map.insert(key.to_string(), kib.saturating_mul(1024));
    };
    put("MemTotal", info.mem_total);
    put("MemFree", info.mem_free);
    if let Some(available) = info.mem_available {
        put("MemAvailable", available);
    }
    put("Buffers", info.buffers);
    put("Cached", info.cached);
    put("SwapTotal", info.swap_total);
    put("SwapFree", info.swap_free);
    Some(map)
}

#[cfg(not(feature = "procfs-backend"))]
fn procfs_meminfo(_ctx: &Ctx) -> Option<BTreeMap<String, u64>> {
    None
}

fn edac_modules(ctx: &Ctx) -> Vec<MemoryModule> {
    let fs = ctx.fs;
    let mut out = Vec::new();
    for mc in fs.read_dir_opt(&fs.sys_path("devices/system/edac/mc")) {
        for dimm in fs.read_dir_opt(&mc) {
            if !dimm
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("dimm"))
            {
                continue;
            }
            let Some(size) = fs
                .read_trimmed(&dimm.join("dimm_size"))
                .and_then(|s| parse_edac_size(&s))
            else {
                continue;
            };
            let source = Source::sysfs(dimm.join("dimm_size").display().to_string());
            out.push(MemoryModule {
                locator: fs.read_trimmed(&dimm.join("dimm_label")),
                bank: None,
                manufacturer: None,
                part_number: None,
                serial: None,
                size: Metric::supported(size, Unit::Bytes, source.clone()),
                speed: Metric::unsupported(Unit::Megahertz, source.clone()),
                rated_speed: Metric::unsupported(Unit::Megahertz, source.clone()),
                memory_type: fs.read_trimmed(&dimm.join("dimm_mem_type")),
                form_factor: fs.read_trimmed(&dimm.join("dimm_dev_type")),
                rank: None,
                voltage: Metric::unsupported(Unit::Volts, source.clone()),
                source,
            });
        }
    }
    out
}

/// Parse EDAC dimm sizes such as `4096 MB` or `2048 MB (single-bank)`.
fn parse_edac_size(s: &str) -> Option<u64> {
    let mut it = s.split_whitespace();
    let n: u64 = it.next()?.parse().ok()?;
    match it.next() {
        Some("MB") => Some(n * 1024 * 1024),
        Some("GB") => Some(n * 1024 * 1024 * 1024),
        Some("KB") => Some(n * 1024),
        Some(_) | None => Some(n),
    }
}

/// Memory summary obtained from the sysinfo crate when the native procfs read
/// fails on the real system.
#[derive(Debug, Clone, Copy)]
struct SystemMemory {
    total: u64,
    available: u64,
    free: u64,
    swap_total: u64,
    swap_free: u64,
}

#[allow(dead_code)]
fn system_memory_fallback(ctx: &Ctx) -> Option<SystemMemory> {
    #[cfg(feature = "sysinfo-backend")]
    {
        if !ctx.fs.roots().is_system() {
            return None;
        }
        let Ok(mut sys) = sysinfo::System::new() else {
            return None;
        };
        sys.refresh_memory();
        let total = sys.total_memory();
        if total == 0 {
            return None;
        }
        Some(SystemMemory {
            total,
            available: sys.available_memory(),
            free: sys.free_memory(),
            swap_total: sys.total_swap(),
            swap_free: sys.free_swap(),
        })
    }
    #[cfg(not(feature = "sysinfo-backend"))]
    {
        let _ = ctx;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_edac_sizes() {
        assert_eq!(parse_edac_size("4096 MB"), Some(4 * 1024 * 1024 * 1024));
        assert_eq!(
            parse_edac_size("1024 MB (single-bank)"),
            Some(1024 * 1024 * 1024)
        );
        assert_eq!(parse_edac_size("8 GB"), Some(8 * 1024 * 1024 * 1024));
        assert_eq!(parse_edac_size(""), None);
    }

    #[test]
    fn dominant_type() {
        let mk = |t: &str| MemoryModule {
            locator: None,
            bank: None,
            manufacturer: None,
            part_number: None,
            serial: None,
            size: Metric::unsupported(Unit::Bytes, Source::derived("test")),
            speed: Metric::unsupported(Unit::Megahertz, Source::derived("test")),
            rated_speed: Metric::unsupported(Unit::Megahertz, Source::derived("test")),
            memory_type: Some(t.to_string()),
            form_factor: None,
            rank: None,
            voltage: Metric::unsupported(Unit::Volts, Source::derived("test")),
            source: Source::derived("test"),
        };
        let modules = vec![mk("DDR4"), mk("DDR4"), mk("DDR5")];
        assert_eq!(dominant_memory_type(&modules).as_deref(), Some("DDR4"));
    }
}
