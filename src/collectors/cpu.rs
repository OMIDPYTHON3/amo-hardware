//! CPU collector: `/proc/cpuinfo`, `/proc/stat`, cpufreq, topology, caches,
//! NUMA, hwmon temperatures and RAPL power limits.

use crate::backends::hwmon;
use crate::collectors::{
    opt_metric, read_metric_u64, utilization, CpuTime, Ctx, EnergySample, ThrottleCounters,
};
use crate::fs::ReadOnlyRoot;
use crate::models::cpu::{
    khz_to_mhz, CoreTelemetry, CpuCache, CpuCore, CpuInventory, CpuTelemetry, NumaNode,
    ThrottlingInfo,
};
use crate::models::metric::{MeasurementType, Metric, Source, Unit};
use crate::util::parsers::{
    key_value, parse_cpu_list, parse_f64, parse_size_bytes, parse_u64, parse_u64_auto,
};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// Collect static CPU information.
pub fn collect_inventory(ctx: &Ctx) -> CpuInventory {
    let fs = ctx.fs;
    let cpuinfo = fs
        .read_string_opt(&fs.proc_path("cpuinfo"))
        .unwrap_or_default();
    let blocks = parse_cpuinfo(&cpuinfo);
    let first = blocks.first().map(Vec::as_slice).unwrap_or(&[]);

    let vendor_id = field(first, "vendor_id").map(str::to_string);
    let implementer = field(first, "CPU implementer")
        .and_then(parse_u64_auto)
        .map(|v| v as u32);
    let part = field(first, "CPU part")
        .and_then(parse_u64_auto)
        .map(|v| v as u32);
    let vendor = vendor_from(vendor_id.as_deref(), implementer);
    let architecture = CpuInventory::architecture();

    let part_name = match (implementer, part) {
        (Some(i), Some(p)) => crate::vendor::arm::part_name(i, p),
        _ => None,
    };
    let model = if cfg!(target_arch = "x86_64") {
        field(first, "model name")
            .map(str::to_string)
            .or_else(|| part_name.map(str::to_string))
    } else {
        part_name
            .map(|p| {
                let imp = implementer
                    .and_then(crate::vendor::arm::implementer_name)
                    .unwrap_or("ARM");
                format!("{imp} {p}")
            })
            .or_else(|| field(first, "model name").map(str::to_string))
            .or_else(|| field(first, "Hardware").map(str::to_string))
    };

    let cpu_ids = read_cpu_ids(ctx, &blocks);
    let logical_threads = (!cpu_ids.is_empty()).then_some(cpu_ids.len() as u32);

    let mut cores = Vec::new();
    let mut packages = std::collections::BTreeSet::new();
    let mut core_keys = std::collections::BTreeSet::new();
    for id in &cpu_ids {
        let base = fs.sys_path(format!("devices/system/cpu/cpu{id}"));
        let core_id = fs
            .read_u64(&base.join("topology/core_id"))
            .map(|v| v as u32);
        let package_id = fs
            .read_u64(&base.join("topology/physical_package_id"))
            .map(|v| v as u32);
        if let Some(p) = package_id {
            packages.insert(p);
        }
        if let Some(k) = core_id.zip(package_id.or(Some(0))) {
            core_keys.insert(k);
        }
        let siblings = fs
            .read_trimmed(&base.join("topology/thread_siblings_list"))
            .map(|s| parse_cpu_list(&s))
            .unwrap_or_default();
        let min_freq = read_freq(fs, &base, "cpuinfo_min_freq")
            .or_else(|| read_freq(fs, &base, "scaling_min_freq"))
            .map(|khz| {
                Metric::supported(
                    khz_to_mhz(khz),
                    Unit::Megahertz,
                    Source::sysfs(format!("{}/cpufreq/cpuinfo_min_freq", base.display())),
                )
            })
            .unwrap_or_else(|| {
                Metric::unsupported(
                    Unit::Megahertz,
                    Source::sysfs(format!("{}/cpufreq", base.display())),
                )
            });
        let max_freq = read_freq(fs, &base, "cpuinfo_max_freq")
            .or_else(|| read_freq(fs, &base, "scaling_max_freq"))
            .map(|khz| {
                Metric::supported(
                    khz_to_mhz(khz),
                    Unit::Megahertz,
                    Source::sysfs(format!("{}/cpufreq/cpuinfo_max_freq", base.display())),
                )
            })
            .unwrap_or_else(|| {
                Metric::unsupported(
                    Unit::Megahertz,
                    Source::sysfs(format!("{}/cpufreq", base.display())),
                )
            });
        cores.push(CpuCore {
            id: *id,
            core_id,
            package_id,
            die_id: fs.read_u64(&base.join("topology/die_id")).map(|v| v as u32),
            cluster_id: fs
                .read_u64(&base.join("topology/cluster_id"))
                .map(|v| v as u32),
            thread_siblings: siblings,
            numa_node: numa_node_of(ctx, *id),
            min_freq,
            max_freq,
        });
    }

    let physical_cores = if !core_keys.is_empty() {
        Some(core_keys.len() as u32)
    } else {
        x86_core_count(&blocks, &cpu_ids)
    };
    let sockets = if !packages.is_empty() {
        Some(packages.len() as u32)
    } else {
        let from_cpuinfo = blocks
            .iter()
            .filter_map(|b| field(b, "physical id"))
            .collect::<std::collections::BTreeSet<_>>()
            .len() as u32;
        if from_cpuinfo > 0 {
            Some(from_cpuinfo)
        } else if cpu_ids.is_empty() {
            None
        } else {
            Some(1)
        }
    };

    let mut min_freq = cores
        .iter()
        .filter_map(|c| c.min_freq.value)
        .min()
        .map(|v| Metric::supported(v, Unit::Megahertz, Source::derived("min over CPUs")))
        .unwrap_or_else(|| {
            Metric::unsupported(
                Unit::Megahertz,
                Source::sysfs("/sys/devices/system/cpu/cpu0/cpufreq"),
            )
        });
    let mut max_freq = cores
        .iter()
        .filter_map(|c| c.max_freq.value)
        .max()
        .map(|v| Metric::supported(v, Unit::Megahertz, Source::derived("max over CPUs")))
        .unwrap_or_else(|| {
            Metric::unsupported(
                Unit::Megahertz,
                Source::sysfs("/sys/devices/system/cpu/cpu0/cpufreq"),
            )
        });

    if min_freq.value.is_none() && max_freq.value.is_none() {
        if let Some(hz) = device_tree_cpu_clock(ctx) {
            min_freq = Metric::supported(
                hz / 1_000_000,
                Unit::Megahertz,
                Source::devicetree("cpus/cpu@*/clock-frequency"),
            );
            max_freq = min_freq.clone();
        }
    }

    let base_freq = field(first, "cpu MHz")
        .and_then(parse_f64)
        .map(|mhz| {
            Metric::supported(
                mhz.round() as u64,
                Unit::Megahertz,
                Source::procfs("/proc/cpuinfo"),
            )
        })
        .unwrap_or_else(|| Metric::unsupported(Unit::Megahertz, Source::procfs("/proc/cpuinfo")));

    let mut flags: Vec<String> = field(first, "flags")
        .or_else(|| field(first, "Features"))
        .map(|s| s.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    flags.sort();
    flags.dedup();

    let scaling_driver =
        fs.read_trimmed(&fs.sys_path("devices/system/cpu/cpu0/cpufreq/scaling_driver"));
    let governors = fs
        .read_trimmed(&fs.sys_path("devices/system/cpu/cpu0/cpufreq/scaling_available_governors"))
        .map(|s| s.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();

    CpuInventory {
        vendor,
        vendor_id,
        model,
        architecture,
        implementer,
        part,
        family: field(first, "cpu family")
            .and_then(parse_u64)
            .map(|v| v as u32),
        model_number: field(first, "model").and_then(parse_u64).map(|v| v as u32),
        stepping: field(first, "stepping")
            .and_then(parse_u64)
            .map(|v| v as u32),
        physical_cores,
        logical_threads,
        sockets,
        microcode: fs
            .read_trimmed(&fs.sys_path("devices/system/cpu/cpu0/microcode/version"))
            .or_else(|| field(first, "microcode").map(str::to_string)),
        min_freq,
        max_freq,
        base_freq,
        flags,
        caches: read_caches(ctx),
        cores,
        numa_nodes: read_numa(ctx),
        bogomips: field(first, "BogoMIPS").and_then(parse_f64),
        hardware: field(first, "Hardware").map(str::to_string),
        revision: field(first, "Revision").map(str::to_string),
        scaling_driver,
        governors,
    }
}

/// Collect live CPU telemetry.
pub fn collect_telemetry(ctx: &Ctx) -> CpuTelemetry {
    let fs = ctx.fs;
    let now = Instant::now();
    let times = read_proc_stat(
        &fs.read_string_opt(&fs.proc_path("stat"))
            .unwrap_or_default(),
    );
    let prev = ctx.state.cpu_times();
    let (times_for_diff, prev_for_diff) = match prev {
        Some(prev) => (times.clone(), Some(prev)),
        None => {
            std::thread::sleep(Duration::from_millis(20));
            let second = read_proc_stat(
                &fs.read_string_opt(&fs.proc_path("stat"))
                    .unwrap_or_default(),
            );
            (second, Some(times))
        }
    };
    ctx.state.set_cpu_times(times_for_diff.clone());

    let usage_for = |id: Option<u32>| -> Option<f64> {
        let prev = prev_for_diff.as_ref()?.iter().find(|t| t.id == id)?;
        let now = times_for_diff.iter().find(|t| t.id == id)?;
        utilization(
            (prev.total.saturating_sub(prev.idle), prev.total),
            (now.total.saturating_sub(now.idle), now.total),
        )
    };

    let cpuinfo_text = fs
        .read_string_opt(&fs.proc_path("cpuinfo"))
        .unwrap_or_default();
    let blocks = parse_cpuinfo(&cpuinfo_text);
    let mhz_by_cpu = x86_mhz_map(&blocks);
    let temps = read_cpu_temps(ctx);
    let throttle = read_throttle(ctx);
    let cpu_ids = read_cpu_ids(ctx, &blocks);

    let cores = cpu_ids
        .iter()
        .map(|id| {
            let base = fs.sys_path(format!("devices/system/cpu/cpu{id}"));
            let freq = read_freq(fs, &base, "scaling_cur_freq")
                .map(|khz| {
                    Metric::supported(
                        khz_to_mhz(khz),
                        Unit::Megahertz,
                        Source::sysfs(format!("{}/cpufreq/scaling_cur_freq", base.display())),
                    )
                })
                .or_else(|| {
                    mhz_by_cpu.get(id).map(|mhz| {
                        Metric::supported(*mhz, Unit::Megahertz, Source::procfs("/proc/cpuinfo"))
                    })
                })
                .unwrap_or_else(|| {
                    Metric::unsupported(
                        Unit::Megahertz,
                        Source::sysfs(format!("{}/cpufreq", base.display())),
                    )
                });
            let min_freq = read_freq(fs, &base, "cpuinfo_min_freq")
                .map(|khz| {
                    Metric::supported(
                        khz_to_mhz(khz),
                        Unit::Megahertz,
                        Source::sysfs(format!("{}/cpufreq/cpuinfo_min_freq", base.display())),
                    )
                })
                .unwrap_or_else(|| {
                    Metric::unsupported(
                        Unit::Megahertz,
                        Source::sysfs(format!("{}/cpufreq", base.display())),
                    )
                });
            let max_freq = read_freq(fs, &base, "cpuinfo_max_freq")
                .map(|khz| {
                    Metric::supported(
                        khz_to_mhz(khz),
                        Unit::Megahertz,
                        Source::sysfs(format!("{}/cpufreq/cpuinfo_max_freq", base.display())),
                    )
                })
                .unwrap_or_else(|| {
                    Metric::unsupported(
                        Unit::Megahertz,
                        Source::sysfs(format!("{}/cpufreq", base.display())),
                    )
                });
            let governor = fs.read_trimmed(&base.join("cpufreq/scaling_governor"));
            let core_id = fs
                .read_u64(&base.join("topology/core_id"))
                .map(|v| v as u32);
            let temperature = core_id
                .and_then(|c| temps.cores.get(&c).copied())
                .map(|t| Metric::supported(t, Unit::Celsius, Source::sysfs("/sys/class/hwmon")))
                .unwrap_or_else(|| {
                    Metric::unsupported(Unit::Celsius, Source::sysfs("/sys/class/hwmon"))
                });
            CoreTelemetry {
                id: *id,
                usage: opt_metric(
                    usage_for(Some(*id)),
                    Unit::Percent,
                    Source::procfs("/proc/stat"),
                )
                .with_measurement(MeasurementType::Rate),
                frequency: freq,
                min_freq,
                max_freq,
                temperature,
                governor,
            }
        })
        .collect();

    let usage = opt_metric(usage_for(None), Unit::Percent, Source::procfs("/proc/stat"))
        .with_measurement(MeasurementType::Rate);
    let package_temperature = temps
        .package
        .map(|t| Metric::supported(t, Unit::Celsius, Source::sysfs("/sys/class/hwmon")))
        .unwrap_or_else(|| Metric::unsupported(Unit::Celsius, Source::sysfs("/sys/class/hwmon")));
    let package_power = read_package_power(ctx, now);
    let (pl1, pl2) = read_power_limits(ctx);
    let voltage = read_cpu_voltage(ctx)
        .map(|v| Metric::supported(v, Unit::Volts, Source::sysfs("/sys/class/hwmon")))
        .unwrap_or_else(|| Metric::unsupported(Unit::Volts, Source::sysfs("/sys/class/hwmon")));

    let throttling = build_throttling(ctx, throttle);

    let stat = fs
        .read_string_opt(&fs.proc_path("stat"))
        .unwrap_or_default();
    let stat_value = |key: &str| -> Metric<u64> {
        stat.lines()
            .find_map(|l| l.strip_prefix(key).and_then(parse_u64))
            .map(|v| {
                Metric::supported(v, Unit::Count, Source::procfs("/proc/stat"))
                    .with_measurement(MeasurementType::Counter)
            })
            .unwrap_or_else(|| Metric::unsupported(Unit::Count, Source::procfs("/proc/stat")))
    };

    CpuTelemetry {
        usage,
        cores,
        package_temperature,
        package_power,
        pl1,
        pl2,
        voltage,
        throttling,
        context_switches: stat_value("ctxt"),
        processes_running: stat_value("procs_running"),
        processes_blocked: stat_value("procs_blocked"),
    }
}

impl CpuInventory {
    /// Architecture string of the running machine.
    pub fn architecture() -> String {
        std::env::consts::ARCH.to_string()
    }
}

fn vendor_from(vendor_id: Option<&str>, implementer: Option<u32>) -> Option<String> {
    if let Some(v) = vendor_id {
        let name = match v {
            "GenuineIntel" => "Intel",
            "AuthenticAMD" => "AMD",
            "HygonGenuine" => "Hygon",
            "CentaurHauls" => "Centaur",
            "Vortex86 SoC" => "Vortex",
            other => other,
        };
        return Some(name.to_string());
    }
    implementer
        .and_then(crate::vendor::arm::implementer_name)
        .map(str::to_string)
}

/// Parse `/proc/cpuinfo` into per-processor key/value blocks.
pub fn parse_cpuinfo(text: &str) -> Vec<Vec<(&str, &str)>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if let Some(kv) = key_value(line) {
            cur.push(kv);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn field<'a>(block: &'a [(&str, &str)], key: &str) -> Option<&'a str> {
    block.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn read_cpu_ids(ctx: &Ctx, blocks: &[Vec<(&str, &str)>]) -> Vec<u32> {
    let fs = ctx.fs;
    let online = fs
        .read_trimmed(&fs.sys_path("devices/system/cpu/online"))
        .map(|s| parse_cpu_list(&s))
        .unwrap_or_default();
    if !online.is_empty() {
        return online;
    }
    let mut from_dirs: Vec<u32> = fs
        .read_dir_opt(&fs.sys_path("devices/system/cpu"))
        .into_iter()
        .filter_map(|p| {
            let name = p.file_name()?.to_str()?;
            name.strip_prefix("cpu")?.parse().ok()
        })
        .collect();
    from_dirs.sort_unstable();
    from_dirs.dedup();
    if !from_dirs.is_empty() {
        return from_dirs;
    }
    blocks
        .iter()
        .filter_map(|b| field(b, "processor").and_then(parse_u64).map(|v| v as u32))
        .collect()
}

fn x86_core_count(blocks: &[Vec<(&str, &str)>], ids: &[u32]) -> Option<u32> {
    let first = blocks.first()?;
    let per_socket = field(first, "cpu cores").and_then(parse_u64).unwrap_or(0);
    let sockets = blocks
        .iter()
        .filter_map(|b| field(b, "physical id"))
        .collect::<std::collections::BTreeSet<_>>()
        .len() as u64;
    if per_socket > 0 && sockets > 0 {
        return Some((per_socket * sockets) as u32);
    }
    if ids.is_empty() {
        None
    } else {
        // ARM systems generally have one thread per core.
        Some(ids.len() as u32)
    }
}

fn read_freq(fs: &ReadOnlyRoot, base: &Path, file: &str) -> Option<u64> {
    let path = base.join("cpufreq").join(file);
    let text = fs.read_string_opt(&path)?;
    parse_u64(&text)
}

fn device_tree_cpu_clock(ctx: &Ctx) -> Option<u64> {
    let cpus = ctx.fs.sys_path("firmware/devicetree/base/cpus");
    for cpu in ctx.fs.read_dir_opt(&cpus) {
        if let Some(bytes) = ctx.fs.read_bytes_opt(&cpu.join("clock-frequency")) {
            if let Some(hz) = crate::util::parsers::be_u32(&bytes) {
                return Some(hz as u64);
            }
        }
    }
    None
}

fn read_caches(ctx: &Ctx) -> Vec<CpuCache> {
    let fs = ctx.fs;
    let first_cpu = fs
        .read_trimmed(&fs.sys_path("devices/system/cpu/online"))
        .and_then(|s| parse_cpu_list(&s).first().copied())
        .unwrap_or(0);
    let cache_root = fs.sys_path(format!("devices/system/cpu/cpu{first_cpu}/cache"));
    let mut caches = Vec::new();
    for dir in fs.read_dir_opt(&cache_root) {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with("index") {
            continue;
        }
        let level = fs.read_u64(&dir.join("level")).unwrap_or(0) as u32;
        let kind = fs
            .read_trimmed(&dir.join("type"))
            .unwrap_or_else(|| "unknown".into());
        let size = fs
            .read_trimmed(&dir.join("size"))
            .and_then(|s| parse_size_bytes(&s))
            .map(|v| {
                Metric::supported(
                    v,
                    Unit::Bytes,
                    Source::sysfs(format!("{}/size", dir.display())),
                )
            })
            .unwrap_or_else(|| {
                Metric::unsupported(
                    Unit::Bytes,
                    Source::sysfs(format!("{}/size", dir.display())),
                )
            });
        caches.push(CpuCache {
            level,
            kind,
            size,
            shared_cpus: fs
                .read_trimmed(&dir.join("shared_cpu_list"))
                .map(|s| parse_cpu_list(&s))
                .unwrap_or_default(),
            ways: fs
                .read_u64(&dir.join("ways_of_associativity"))
                .map(|v| v as u32),
            line_size: fs
                .read_u64(&dir.join("coherency_line_size"))
                .map(|v| v as u32),
            sets: fs.read_u64(&dir.join("number_of_sets")).map(|v| v as u32),
        });
    }
    if caches.is_empty() {
        // Fall back to the single cache size reported by cpuinfo, without
        // claiming a level the kernel does not tell us.
        let cpuinfo = fs
            .read_string_opt(&fs.proc_path("cpuinfo"))
            .unwrap_or_default();
        if let Some(size) = parse_cpuinfo(&cpuinfo)
            .first()
            .and_then(|b| field(b, "cache size"))
            .and_then(parse_size_bytes)
        {
            caches.push(CpuCache {
                level: 0,
                kind: "reported".into(),
                size: Metric::supported(size, Unit::Bytes, Source::procfs("/proc/cpuinfo")),
                shared_cpus: Vec::new(),
                ways: None,
                line_size: None,
                sets: None,
            });
        }
    }
    caches.sort_by_key(|c| (c.level, c.kind.clone()));
    caches
}

fn read_numa(ctx: &Ctx) -> Vec<NumaNode> {
    let fs = ctx.fs;
    let mut nodes = Vec::new();
    for dir in fs.read_dir_opt(&fs.sys_path("devices/system/node")) {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(id) = name
            .strip_prefix("node")
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let meminfo = fs.read_string_opt(&dir.join("meminfo")).unwrap_or_default();
        let mem = |key: &str| -> Metric<u64> {
            meminfo
                .lines()
                .find_map(|l| {
                    l.split_once(key).and_then(|(_, rest)| {
                        crate::util::parsers::parse_meminfo_bytes(
                            rest.trim_start_matches(|c: char| c == ':' || c.is_whitespace()),
                        )
                    })
                })
                .map(|v| {
                    Metric::supported(
                        v,
                        Unit::Bytes,
                        Source::sysfs(format!("{}/meminfo", dir.display())),
                    )
                })
                .unwrap_or_else(|| {
                    Metric::unsupported(
                        Unit::Bytes,
                        Source::sysfs(format!("{}/meminfo", dir.display())),
                    )
                })
        };
        nodes.push(NumaNode {
            id,
            cpus: fs
                .read_trimmed(&dir.join("cpulist"))
                .map(|s| parse_cpu_list(&s))
                .unwrap_or_default(),
            memory_total: mem("MemTotal"),
            memory_free: mem("MemFree"),
            distance: fs
                .read_trimmed(&dir.join("distance"))
                .map(|s| {
                    s.split_whitespace()
                        .filter_map(|v| v.parse().ok())
                        .collect()
                })
                .unwrap_or_default(),
        });
    }
    nodes.sort_by_key(|n| n.id);
    nodes
}

fn numa_node_of(ctx: &Ctx, cpu: u32) -> Option<u32> {
    let fs = ctx.fs;
    for dir in fs.read_dir_opt(&fs.sys_path("devices/system/node")) {
        let Some(id) = dir
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("node"))
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let list = fs
            .read_trimmed(&dir.join("cpulist"))
            .map(|s| parse_cpu_list(&s))
            .unwrap_or_default();
        if list.contains(&cpu) {
            return Some(id);
        }
    }
    None
}

/// Parse `/proc/stat` CPU time lines.
pub fn read_proc_stat(text: &str) -> Vec<CpuTime> {
    let mut out = Vec::new();
    for line in text.lines() {
        let (id, rest) = if let Some(rest) = line.strip_prefix("cpu ") {
            (None, rest)
        } else if let Some(rest) = line.strip_prefix("cpu") {
            let (num, rest) = rest.split_once(' ').unwrap_or((rest, ""));
            match num.parse::<u32>() {
                Ok(id) => (Some(id), rest),
                Err(_) => continue,
            }
        } else {
            continue;
        };
        let fields: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        if fields.len() < 4 {
            continue;
        }
        let get = |i: usize| fields.get(i).copied().unwrap_or(0);
        let idle = get(3) + get(4);
        let total = get(0) + get(1) + get(2) + get(3) + get(4) + get(5) + get(6) + get(7);
        out.push(CpuTime { id, idle, total });
    }
    out
}

fn x86_mhz_map(blocks: &[Vec<(&str, &str)>]) -> HashMap<u32, u64> {
    let mut map = HashMap::new();
    for (idx, block) in blocks.iter().enumerate() {
        let id = field(block, "processor")
            .and_then(parse_u64)
            .map(|v| v as u32)
            .unwrap_or(idx as u32);
        if let Some(mhz) = field(block, "cpu MHz").and_then(parse_f64) {
            map.insert(id, mhz.round() as u64);
        }
    }
    map
}

#[derive(Default)]
struct CpuTemps {
    package: Option<f64>,
    cores: HashMap<u32, f64>,
}

fn read_cpu_temps(ctx: &Ctx) -> CpuTemps {
    let fs = ctx.fs;
    let mut temps = CpuTemps::default();
    let chips = hwmon::by_name(
        fs,
        &[
            "coretemp",
            "k10temp",
            "zenpower",
            "cpu_thermal",
            "soc_thermal",
        ],
    );
    for chip in &chips {
        for input in hwmon::inputs(fs, chip) {
            if input.kind != hwmon::InputKind::Temperature {
                continue;
            }
            let Some(value) = input.value(fs) else {
                continue;
            };
            let label = input.label.clone().unwrap_or_default();
            if label.starts_with("Package id") || label == "Tctl" || label == "Tdie" {
                temps.package.get_or_insert(value);
            } else if let Some(n) = label
                .strip_prefix("Core ")
                .and_then(|n| n.trim().parse::<u32>().ok())
            {
                temps.cores.entry(n).or_insert(value);
            }
        }
        if temps.package.is_none() {
            if let Some(t) = hwmon::temperature(fs, chip, 1) {
                temps.package = Some(t);
            }
        }
    }
    if temps.package.is_none() {
        for zone in fs.read_dir_opt(&fs.sys_path("class/thermal")) {
            let kind = fs.read_trimmed(&zone.join("type")).unwrap_or_default();
            if kind.contains("x86_pkg_temp")
                || kind.contains("cpu-thermal")
                || kind.contains("soc-thermal")
            {
                if let Some(raw) = fs.read_f64(&zone.join("temp")) {
                    temps.package = Some(raw / 1000.0);
                    break;
                }
            }
        }
    }
    temps
}

fn cpu_hwmon_chips(ctx: &Ctx) -> Vec<hwmon::HwmonChip> {
    hwmon::by_name(
        ctx.fs,
        &[
            "coretemp",
            "k10temp",
            "zenpower",
            "cpu_thermal",
            "soc_thermal",
        ],
    )
}

fn read_cpu_voltage(ctx: &Ctx) -> Option<f64> {
    for chip in cpu_hwmon_chips(ctx) {
        for input in hwmon::inputs(ctx.fs, &chip) {
            if input.kind != hwmon::InputKind::Voltage {
                continue;
            }
            let label = input.label.as_deref().unwrap_or("");
            if label.to_ascii_lowercase().contains("vcore")
                || label.to_ascii_lowercase().contains("cpu")
                || label.to_ascii_lowercase().contains("vdd")
            {
                if let Some(v) = input.value(ctx.fs) {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn read_package_power(ctx: &Ctx, now: Instant) -> Metric<f64> {
    // Direct hwmon power reading first (instantaneous).
    for chip in cpu_hwmon_chips(ctx) {
        for input in hwmon::inputs(ctx.fs, &chip) {
            if input.kind == hwmon::InputKind::Power {
                if let Some(v) = input.value(ctx.fs) {
                    return Metric::supported(
                        v,
                        Unit::Watts,
                        Source::sysfs(input.path.display().to_string()),
                    );
                }
            }
        }
    }
    // RAPL energy counter delta.
    let Some(dir) = rapl_package_dir(ctx) else {
        return Metric::unsupported(Unit::Watts, Source::sysfs("/sys/class/powercap"));
    };
    let Some(energy) = ctx.fs.read_u64(&dir.join("energy_uj")) else {
        return Metric::unsupported(
            Unit::Watts,
            Source::sysfs(dir.join("energy_uj").display().to_string()),
        );
    };
    let max = ctx
        .fs
        .read_u64(&dir.join("max_energy_range_uj"))
        .unwrap_or(u64::MAX);
    let prev = ctx.state.energy("cpu.package");
    ctx.state.set_energy(
        "cpu.package",
        EnergySample {
            energy_uj: energy,
            at: now,
        },
    );
    let Some(prev) = prev else {
        return Metric::unavailable(
            Unit::Watts,
            Source::sysfs(dir.join("energy_uj").display().to_string()),
        )
        .with_measurement(MeasurementType::Rate);
    };
    let elapsed = now.duration_since(prev.at).as_secs_f64();
    if elapsed <= 0.0 {
        return Metric::unavailable(
            Unit::Watts,
            Source::sysfs(dir.join("energy_uj").display().to_string()),
        );
    }
    let delta = if energy >= prev.energy_uj {
        energy - prev.energy_uj
    } else {
        max.saturating_sub(prev.energy_uj).saturating_add(energy)
    };
    Metric::supported(
        delta as f64 / 1_000_000.0 / elapsed,
        Unit::Watts,
        Source::derived("RAPL energy delta"),
    )
    .with_measurement(MeasurementType::Rate)
}

fn rapl_package_dir(ctx: &Ctx) -> Option<std::path::PathBuf> {
    for dir in ctx.fs.read_dir_opt(&ctx.fs.sys_path("class/powercap")) {
        let name = ctx.fs.read_trimmed(&dir.join("name")).unwrap_or_default();
        if name == "package-0" {
            return Some(dir);
        }
    }
    None
}

fn read_power_limits(ctx: &Ctx) -> (Metric<f64>, Metric<f64>) {
    let Some(dir) = rapl_package_dir(ctx) else {
        let src = Source::sysfs("/sys/class/powercap");
        return (
            Metric::unsupported(Unit::Watts, src.clone()),
            Metric::unsupported(Unit::Watts, src),
        );
    };
    let limit = |n: u32| -> Metric<f64> {
        read_metric_u64(
            ctx.fs,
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
    (limit(0), limit(1))
}

fn read_throttle(ctx: &Ctx) -> ThrottleCounters {
    let base = ctx.fs.sys_path("devices/system/cpu/cpu0/thermal_throttle");
    let read = |name: &str| ctx.fs.read_u64(&base.join(name)).unwrap_or(0);
    ThrottleCounters {
        thermal: read("package_throttle_count"),
        power: read("package_power_limit_count"),
        core: read("core_throttle_count"),
    }
}

fn build_throttling(ctx: &Ctx, now: ThrottleCounters) -> ThrottlingInfo {
    let fs = ctx.fs;
    let base = fs.sys_path("devices/system/cpu/cpu0/thermal_throttle");
    let prev = ctx.state.throttle();
    ctx.state.set_throttle(now);
    let throttled = match prev {
        Some(prev) => Metric::supported(
            now.thermal > prev.thermal || now.power > prev.power || now.core > prev.core,
            Unit::State,
            Source::derived("throttle counter delta"),
        ),
        None => Metric::unavailable(Unit::State, Source::derived("throttle counter delta")),
    };
    let turbo = fs
        .read_u64(&fs.sys_path("devices/system/cpu/cpufreq/boost"))
        .map(|v| v != 0)
        .or_else(|| {
            fs.read_u64(&fs.sys_path("devices/system/cpu/intel_pstate/no_turbo"))
                .map(|v| v == 0)
        })
        .map(|enabled| {
            Metric::supported(
                enabled,
                Unit::State,
                Source::sysfs("/sys/devices/system/cpu/cpufreq/boost"),
            )
        })
        .unwrap_or_else(|| {
            Metric::unsupported(
                Unit::State,
                Source::sysfs("/sys/devices/system/cpu/cpufreq/boost"),
            )
        });

    ThrottlingInfo {
        thermal_events: read_metric_u64(
            fs,
            &base.join("package_throttle_count"),
            Unit::Count,
            Source::sysfs(base.join("package_throttle_count").display().to_string()),
        )
        .with_measurement(MeasurementType::Counter),
        power_events: read_metric_u64(
            fs,
            &base.join("package_power_limit_count"),
            Unit::Count,
            Source::sysfs(base.join("package_power_limit_count").display().to_string()),
        )
        .with_measurement(MeasurementType::Counter),
        core_events: read_metric_u64(
            fs,
            &base.join("core_throttle_count"),
            Unit::Count,
            Source::sysfs(base.join("core_throttle_count").display().to_string()),
        )
        .with_measurement(MeasurementType::Counter),
        turbo,
        throttled,
        scaling_driver: fs
            .read_trimmed(&fs.sys_path("devices/system/cpu/cpu0/cpufreq/scaling_driver")),
        governor: fs.read_trimmed(&fs.sys_path("devices/system/cpu/cpu0/cpufreq/scaling_governor")),
        energy_performance_preference: fs.read_trimmed(
            &fs.sys_path("devices/system/cpu/cpu0/cpufreq/energy_performance_preference"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const X86_CPUINFO: &str = "\
processor\t: 0
vendor_id\t: GenuineIntel
cpu family\t: 6
model\t\t: 158
model name\t: Intel(R) Core(TM) i7-8700 CPU @ 3.20GHz
stepping\t: 10
microcode\t: 0xea
cpu MHz\t\t: 3192.000
cache size\t: 12288 KB
physical id\t: 0
siblings\t: 12
core id\t\t: 0
cpu cores\t: 6
flags\t\t: fpu vme msr sse sse2 hypervisor

processor\t: 1
vendor_id\t: GenuineIntel
cpu family\t: 6
model\t\t: 158
model name\t: Intel(R) Core(TM) i7-8700 CPU @ 3.20GHz
stepping\t: 10
cpu MHz\t\t: 3192.000
physical id\t: 0
siblings\t: 12
core id\t\t: 1
cpu cores\t: 6
flags\t\t: fpu vme msr sse sse2
";

    const ARM_CPUINFO: &str = "\
processor\t: 0
BogoMIPS\t: 108.00
Features\t: fp asimd evtstrm crc32 cpuid
CPU implementer\t: 0x41
CPU architecture: 8
CPU variant\t: 0x0
CPU part\t: 0xd08
CPU revision\t: 3
Hardware\t: BCM2711
Revision\t: c03111

processor\t: 1
BogoMIPS\t: 108.00
Features\t: fp asimd evtstrm crc32 cpuid
CPU implementer\t: 0x41
CPU architecture: 8
CPU variant\t: 0x0
CPU part\t: 0xd08
CPU revision\t: 3
";

    #[test]
    fn parses_x86_blocks() {
        let blocks = parse_cpuinfo(X86_CPUINFO);
        assert_eq!(blocks.len(), 2);
        assert_eq!(field(&blocks[0], "vendor_id"), Some("GenuineIntel"));
        assert_eq!(
            vendor_from(Some("GenuineIntel"), None).as_deref(),
            Some("Intel")
        );
        assert_eq!(x86_core_count(&blocks, &[0, 1]), Some(6));
    }

    #[test]
    fn parses_arm_blocks() {
        let blocks = parse_cpuinfo(ARM_CPUINFO);
        assert_eq!(blocks.len(), 2);
        assert_eq!(field(&blocks[0], "CPU part"), Some("0xd08"));
        assert_eq!(vendor_from(None, Some(0x41)).as_deref(), Some("ARM"));
    }

    #[test]
    fn parses_proc_stat() {
        let text = "cpu  100 0 100 800 50 0 0 0 0 0\ncpu0 10 0 10 80 5 0 0 0 0 0\ncpu1 10 0 10 80 5 0 0 0 0 0\nctxt 999\n";
        let times = read_proc_stat(text);
        assert_eq!(times.len(), 3);
        assert_eq!(times[0].id, None);
        assert_eq!(times[0].idle, 850);
        assert_eq!(times[0].total, 1050);
        assert_eq!(times[1].id, Some(0));
    }
}
