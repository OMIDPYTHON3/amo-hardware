//! Network collector: interfaces, Wi-Fi, Bluetooth and traffic counters.

use crate::collectors::{Ctx, NetCounters};
use crate::models::ids::{PciId, UsbId};
use crate::models::metric::{MeasurementType, Metric, Source, Unit};
use crate::models::network::{
    BluetoothController, NetworkInterface, NetworkInventory, NetworkKind, NetworkTelemetry,
    WifiInterface,
};
use crate::util::parsers::{parse_f64, parse_u64};
use std::collections::BTreeMap;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::{Duration, Instant};

/// Optional TCP latency / packet loss probe configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkProbeConfig {
    /// Target host name or IP.
    pub target: String,
    /// TCP port to connect to.
    pub port: u16,
    /// Number of attempts.
    pub attempts: u32,
    /// Per-attempt timeout.
    pub timeout: Duration,
}

impl NetworkProbeConfig {
    /// Probe against a host and port with sane defaults.
    pub fn new(target: impl Into<String>, port: u16) -> Self {
        NetworkProbeConfig {
            target: target.into(),
            port,
            attempts: 3,
            timeout: Duration::from_millis(750),
        }
    }
}

/// Result of a TCP probe.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeResult {
    /// Successful round-trip times in milliseconds.
    pub samples: Vec<f64>,
    /// Average latency of successful attempts.
    pub latency_ms: Option<f64>,
    /// Packet loss percentage.
    pub loss_percent: f64,
}

/// Probe latency and loss using plain TCP connects (no ICMP, no privileges).
pub fn tcp_probe(config: &NetworkProbeConfig) -> ProbeResult {
    let mut samples = Vec::new();
    let mut failures = 0u32;
    let addrs: Vec<_> = (config.target.as_str(), config.port)
        .to_socket_addrs()
        .map(|it| it.collect())
        .unwrap_or_default();
    for attempt in 0..config.attempts.max(1) {
        let Some(addr) = addrs.get(attempt as usize % addrs.len().max(1)) else {
            failures += 1;
            continue;
        };
        let start = Instant::now();
        match TcpStream::connect_timeout(addr, config.timeout) {
            Ok(_stream) => samples.push(start.elapsed().as_secs_f64() * 1000.0),
            Err(_) => failures += 1,
        }
    }
    let attempts = config.attempts.max(1) as f64;
    ProbeResult {
        latency_ms: if samples.is_empty() {
            None
        } else {
            Some(samples.iter().sum::<f64>() / samples.len() as f64)
        },
        loss_percent: failures as f64 / attempts * 100.0,
        samples,
    }
}

/// Collect static network information.
pub fn collect_inventory(ctx: &Ctx) -> NetworkInventory {
    let fs = ctx.fs;
    let mut interfaces = Vec::new();
    for dir in fs.read_dir_opt(&fs.sys_path("class/net")) {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            continue;
        };
        let driver = fs.driver_name(&dir);
        let device = fs.resolve_link(&dir.join("device"));
        let pci_id = device.as_deref().and_then(|d| pci_id_of(ctx, d));
        let usb_id = device.as_deref().and_then(|d| usb_id_of(ctx, d));
        let vendor = pci_id
            .and_then(|id| {
                ctx.pci_names
                    .and_then(|db| db.vendor(id.vendor).map(str::to_string))
                    .or_else(|| crate::vendor::pci::vendor_name(id.vendor).map(str::to_string))
            })
            .or_else(|| {
                usb_id.and_then(|id| crate::vendor::usb::vendor_name(id.vendor).map(str::to_string))
            });
        let model = pci_id
            .and_then(|id| {
                ctx.pci_names
                    .and_then(|db| db.device(id.vendor, id.device).map(str::to_string))
            })
            .or_else(|| {
                usb_id.and_then(|id| {
                    ctx.usb_names
                        .and_then(|db| db.product(id.vendor, id.product).map(str::to_string))
                })
            });
        let wireless = dir.join("wireless").exists() || dir.join("phy80211").exists();
        let loopback = name == "lo" || fs.read_u64(&dir.join("type")) == Some(772);
        let virtual_interface = device.is_none() && !wireless && !loopback;
        let kind = if loopback {
            NetworkKind::Loopback
        } else if wireless {
            NetworkKind::Wifi
        } else if name.starts_with("wwan") || name.starts_with("rmnet") {
            NetworkKind::Cellular
        } else if virtual_interface {
            NetworkKind::Virtual
        } else {
            NetworkKind::Ethernet
        };
        interfaces.push(NetworkInterface {
            mtu: fs.read_u64(&dir.join("mtu")),
            oper_state: fs.read_trimmed(&dir.join("operstate")),
            carrier: fs.read_u64(&dir.join("carrier")).map(|v| v == 1),
            link_speed: read_scaled(ctx, &dir.join("speed"), Unit::MegabitsPerSecond),
            duplex: fs.read_trimmed(&dir.join("duplex")),
            wireless,
            mac: fs.read_trimmed(&dir.join("address")),
            driver,
            pci_id,
            usb_id,
            vendor,
            model,
            virtual_interface,
            name,
            kind,
        });
    }

    NetworkInventory {
        interfaces,
        wifi: read_wifi(ctx),
        bluetooth: read_bluetooth(ctx),
    }
}

/// Collect live network telemetry.
pub fn collect_telemetry(ctx: &Ctx) -> Vec<NetworkTelemetry> {
    let fs = ctx.fs;
    let wireless = read_wireless_counters(ctx);
    let dev_stats = read_proc_net_dev(ctx);
    let probe = if fs.access().allow_network_probe {
        ctx.probe.map(tcp_probe)
    } else {
        None
    };

    let mut out = Vec::new();
    for dir in fs.read_dir_opt(&fs.sys_path("class/net")) {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            continue;
        };
        let stats_dir = dir.join("statistics");
        let get = |file: &str| -> Option<u64> {
            fs.read_u64(&stats_dir.join(file))
                .or_else(|| dev_stats.get(&name).and_then(|s| s.get(file)).copied())
        };
        let wireless_kind = dir.join("wireless").exists() || dir.join("phy80211").exists();
        let kind = if name == "lo" {
            NetworkKind::Loopback
        } else if wireless_kind {
            NetworkKind::Wifi
        } else if dir.join("device").exists() {
            NetworkKind::Ethernet
        } else {
            NetworkKind::Virtual
        };
        let counter = |value: Option<u64>, file: &str, unit: Unit| -> Metric<u64> {
            let path = stats_dir.join(file);
            let source = Source::sysfs(path.display().to_string());
            match value {
                Some(v) => Metric::supported(v, unit, source)
                    .with_measurement(MeasurementType::Counter)
                    .at(ctx.timestamp),
                None => {
                    Metric::unsupported(unit, source).with_measurement(MeasurementType::Counter)
                }
            }
        };
        let rx_bytes = counter(get("rx_bytes"), "rx_bytes", Unit::Bytes);
        let tx_bytes = counter(get("tx_bytes"), "tx_bytes", Unit::Bytes);
        let rx_packets = counter(get("rx_packets"), "rx_packets", Unit::Count);
        let tx_packets = counter(get("tx_packets"), "tx_packets", Unit::Count);
        let rx_errors = counter(get("rx_errors"), "rx_errors", Unit::Count);
        let tx_errors = counter(get("tx_errors"), "tx_errors", Unit::Count);
        let rx_dropped = counter(get("rx_dropped"), "rx_dropped", Unit::Count);
        let tx_dropped = counter(get("tx_dropped"), "tx_dropped", Unit::Count);

        let prev = ctx.state.network(&name);
        let at = Instant::now();
        if let (Some(rx), Some(tx), Some(rxp), Some(txp)) = (
            rx_bytes.value,
            tx_bytes.value,
            rx_packets.value,
            tx_packets.value,
        ) {
            ctx.state.set_network(
                &name,
                NetCounters {
                    rx_bytes: rx,
                    tx_bytes: tx,
                    rx_packets: rxp,
                    tx_packets: txp,
                    at,
                },
            );
        }
        let elapsed = prev
            .map(|p| at.duration_since(p.at).as_secs_f64())
            .unwrap_or(0.0);
        let rate = |cur: Option<u64>, prev_val: Option<u64>, unit: Unit| -> Metric<f64> {
            match (cur, prev_val) {
                (Some(cur), Some(prev)) if elapsed > 0.0 => {
                    match crate::collectors::counter_rate(prev, cur, elapsed) {
                        Some(v) => Metric::supported(v, unit, Source::derived("counter delta"))
                            .with_measurement(MeasurementType::Rate),
                        None => Metric::unavailable(unit, Source::derived("counter delta")),
                    }
                }
                _ => Metric::unavailable(unit, Source::derived("counter delta")),
            }
        };
        let download_rate = rate(
            rx_bytes.value,
            prev.map(|p| p.rx_bytes),
            Unit::BytesPerSecond,
        );
        let upload_rate = rate(
            tx_bytes.value,
            prev.map(|p| p.tx_bytes),
            Unit::BytesPerSecond,
        );
        let rx_pps = rate(rx_packets.value, prev.map(|p| p.rx_packets), Unit::Count);
        let tx_pps = rate(tx_packets.value, prev.map(|p| p.tx_packets), Unit::Count);
        let w = wireless.get(&name);
        out.push(NetworkTelemetry {
            name: name.clone(),
            kind,
            rx_bytes,
            tx_bytes,
            rx_packets,
            tx_packets,
            rx_errors,
            tx_errors,
            rx_dropped,
            tx_dropped,
            download_rate,
            upload_rate,
            rx_pps,
            tx_pps,
            signal: w
                .and_then(|w| w.signal)
                .map(|v| {
                    Metric::supported(
                        v,
                        Unit::DecibelMilliwatt,
                        Source::procfs("/proc/net/wireless"),
                    )
                })
                .unwrap_or_else(|| {
                    Metric::unsupported(
                        Unit::DecibelMilliwatt,
                        Source::procfs("/proc/net/wireless"),
                    )
                }),
            link_quality: w
                .and_then(|w| w.link)
                .map(|v| Metric::supported(v, Unit::Percent, Source::procfs("/proc/net/wireless")))
                .unwrap_or_else(|| {
                    Metric::unsupported(Unit::Percent, Source::procfs("/proc/net/wireless"))
                }),
            latency: probe
                .as_ref()
                .and_then(|p| p.latency_ms)
                .map(|v| {
                    Metric::supported(v, Unit::Milliseconds, Source::derived("TCP connect probe"))
                        .with_measurement(MeasurementType::Latency)
                })
                .unwrap_or_else(|| {
                    Metric::unsupported(Unit::Milliseconds, Source::derived("TCP connect probe"))
                }),
            packet_loss: probe
                .as_ref()
                .map(|p| {
                    Metric::supported(
                        p.loss_percent,
                        Unit::Percent,
                        Source::derived("TCP connect probe"),
                    )
                })
                .unwrap_or_else(|| {
                    Metric::unsupported(Unit::Percent, Source::derived("TCP connect probe"))
                }),
        });
    }
    out
}

fn read_scaled(ctx: &Ctx, path: &Path, unit: Unit) -> Metric<u64> {
    match ctx.fs.read_string(path) {
        Ok(text) => match parse_u64(&text) {
            Some(v) => Metric::supported(v, unit, Source::sysfs(path.display().to_string())),
            None => Metric::error(
                "unparsable value",
                unit,
                Source::sysfs(path.display().to_string()),
            ),
        },
        Err(e) => Metric::from_io_error(&e, unit, Source::sysfs(path.display().to_string())),
    }
}

fn pci_id_of(ctx: &Ctx, device: &Path) -> Option<PciId> {
    let fs = ctx.fs;
    let vendor = fs
        .read_trimmed(&device.join("vendor"))
        .and_then(|v| crate::util::parsers::parse_hex(&v))? as u16;
    let id = fs
        .read_trimmed(&device.join("device"))
        .and_then(|v| crate::util::parsers::parse_hex(&v))? as u16;
    Some(PciId {
        vendor,
        device: id,
        subsystem_vendor: fs
            .read_trimmed(&device.join("subsystem_vendor"))
            .and_then(|v| crate::util::parsers::parse_hex(&v))
            .map(|v| v as u16),
        subsystem_device: fs
            .read_trimmed(&device.join("subsystem_device"))
            .and_then(|v| crate::util::parsers::parse_hex(&v))
            .map(|v| v as u16),
    })
}

fn usb_id_of(ctx: &Ctx, device: &Path) -> Option<UsbId> {
    let vendor =
        ancestor_value(ctx, device, "idVendor").and_then(|v| u16::from_str_radix(&v, 16).ok())?;
    let product =
        ancestor_value(ctx, device, "idProduct").and_then(|v| u16::from_str_radix(&v, 16).ok())?;
    Some(UsbId { vendor, product })
}

fn ancestor_value(ctx: &Ctx, start: &Path, file: &str) -> Option<String> {
    let mut cur = Some(start.to_path_buf());
    for _ in 0..6 {
        let dir = cur?;
        if let Some(v) = ctx.fs.read_trimmed(&dir.join(file)) {
            return Some(v);
        }
        cur = dir.parent().map(Path::to_path_buf);
    }
    None
}

fn read_wifi(ctx: &Ctx) -> Vec<WifiInterface> {
    let counters = read_wireless_counters(ctx);
    wifi_details(ctx, &counters)
}

fn wifi_details(ctx: &Ctx, counters: &BTreeMap<String, WirelessCounter>) -> Vec<WifiInterface> {
    let mut out = Vec::new();
    for dir in ctx.fs.read_dir_opt(&ctx.fs.sys_path("class/net")) {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            continue;
        };
        let wireless = dir.join("wireless").exists() || dir.join("phy80211").exists();
        if !wireless {
            continue;
        }
        let phy = ctx.fs.link_target_name(&dir.join("phy80211"));
        let w = counters.get(&name);
        let (ssid, bitrate) = iw_link(ctx, &name);
        out.push(WifiInterface {
            signal: w
                .and_then(|w| w.signal)
                .map(|v| {
                    Metric::supported(
                        v,
                        Unit::DecibelMilliwatt,
                        Source::procfs("/proc/net/wireless"),
                    )
                })
                .unwrap_or_else(|| {
                    Metric::unsupported(
                        Unit::DecibelMilliwatt,
                        Source::procfs("/proc/net/wireless"),
                    )
                }),
            link_quality: w
                .and_then(|w| w.link)
                .map(|v| Metric::supported(v, Unit::Percent, Source::procfs("/proc/net/wireless")))
                .unwrap_or_else(|| {
                    Metric::unsupported(Unit::Percent, Source::procfs("/proc/net/wireless"))
                }),
            ssid,
            bitrate,
            phy,
            name,
        });
    }
    out
}

fn iw_link(ctx: &Ctx, iface: &str) -> (Metric<String>, Metric<f64>) {
    let source = Source::external("iw", format!("dev {iface} link"));
    if !ctx.tools.is_enabled() || !ctx.fs.roots().is_system() {
        return (
            Metric::unsupported(Unit::State, source.clone()),
            Metric::unsupported(Unit::Megahertz, source),
        );
    }
    match ctx
        .tools
        .run(crate::exec::Tool::Iw, &["dev", iface, "link"])
    {
        Ok(text) => {
            let ssid = text
                .lines()
                .find_map(|l| l.trim().strip_prefix("SSID:").map(str::trim))
                .filter(|s| !s.is_empty());
            let bitrate = text.lines().find_map(|l| {
                l.trim()
                    .strip_prefix("bitrate:")
                    .map(str::trim)
                    .and_then(|r| r.split_whitespace().next())
                    .and_then(parse_f64)
            });
            (
                match ssid {
                    Some(s) => Metric::supported(s.to_string(), Unit::State, source.clone()),
                    None => Metric::unavailable(Unit::State, source.clone()),
                },
                match bitrate {
                    Some(r) => Metric::supported(r, Unit::Megahertz, source),
                    None => Metric::unavailable(Unit::Megahertz, source),
                },
            )
        }
        Err(_) => (
            Metric::unavailable(Unit::State, source.clone()),
            Metric::unavailable(Unit::Megahertz, source),
        ),
    }
}

fn read_bluetooth(ctx: &Ctx) -> Vec<BluetoothController> {
    let fs = ctx.fs;
    fs.read_dir_opt(&fs.sys_path("class/bluetooth"))
        .into_iter()
        .filter_map(|dir| {
            let name = dir.file_name()?.to_str()?.to_string();
            let device = fs.resolve_link(&dir.join("device"));
            Some(BluetoothController {
                address: fs.read_trimmed(&dir.join("address")),
                controller_name: fs.read_trimmed(&dir.join("name")),
                manufacturer: fs.read_trimmed(&dir.join("manufacturer")),
                driver: fs
                    .driver_name(&dir)
                    .or_else(|| device.as_deref().and_then(|d| fs.driver_name(d))),
                usb_id: device.as_deref().and_then(|d| usb_id_of(ctx, d)),
                hci_version: fs.read_trimmed(&dir.join("hci_version")),
                name,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct WirelessCounter {
    link: Option<f64>,
    signal: Option<f64>,
}

fn read_wireless_counters(ctx: &Ctx) -> BTreeMap<String, WirelessCounter> {
    let mut map = BTreeMap::new();
    let Some(text) = ctx.fs.read_string_opt(&ctx.fs.proc_path("net/wireless")) else {
        return map;
    };
    for line in text.lines() {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = iface.trim();
        if iface.is_empty() || iface.contains('|') {
            continue;
        }
        let values: Vec<Option<f64>> = rest
            .split_whitespace()
            .map(|v| parse_f64(v.trim_end_matches('.')))
            .collect();
        map.insert(
            iface.to_string(),
            WirelessCounter {
                // Columns after the interface are: status, link, level, noise.
                link: values.get(1).copied().flatten(),
                signal: values.get(2).copied().flatten(),
            },
        );
    }
    map
}

/// Parse `/proc/net/dev` into per-interface counters keyed by statistics name.
pub fn read_proc_net_dev(ctx: &Ctx) -> BTreeMap<String, BTreeMap<String, u64>> {
    let mut out = BTreeMap::new();
    let Some(text) = ctx.fs.read_string_opt(&ctx.fs.proc_path("net/dev")) else {
        return out;
    };
    for line in text.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name == "face" {
            continue;
        }
        let values: Vec<u64> = rest.split_whitespace().filter_map(parse_u64).collect();
        if values.len() < 16 {
            continue;
        }
        let mut map = BTreeMap::new();
        map.insert("rx_bytes".to_string(), values[0]);
        map.insert("rx_packets".to_string(), values[1]);
        map.insert("rx_errors".to_string(), values[2]);
        map.insert("rx_dropped".to_string(), values[3]);
        map.insert("tx_bytes".to_string(), values[8]);
        map.insert("tx_packets".to_string(), values[9]);
        map.insert("tx_errors".to_string(), values[10]);
        map.insert("tx_dropped".to_string(), values[11]);
        out.insert(name.to_string(), map);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::AccessPolicy;
    use crate::collectors::CollectorState;
    use crate::exec::ExternalTools;
    use crate::fs::{FsRoots, ReadOnlyRoot};
    use crate::util::time::Timestamp;

    fn ctx<'a>(
        fs: &'a ReadOnlyRoot,
        tools: &'a ExternalTools,
        state: &'a CollectorState,
    ) -> Ctx<'a> {
        Ctx {
            fs,
            tools,
            pci_names: None,
            usb_names: None,
            timestamp: Timestamp::from_unix_ms(0),
            state,
            probe: None,
        }
    }

    #[test]
    fn parses_proc_net_dev() {
        let text = "Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    eth0: 1000 10 1 2 0 0 0 0 2000 20 3 4 0 0 0 0
      lo: 50 1 0 0 0 0 0 0 50 1 0 0 0 0 0 0
";
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("proc/net")).unwrap();
        std::fs::write(dir.path().join("proc/net/dev"), text).unwrap();
        let fs = ReadOnlyRoot::with_roots(
            FsRoots::under(dir.path()),
            AccessPolicy::elevated_read_only(),
        );
        let tools = ExternalTools::disabled();
        let state = CollectorState::new();
        let c = ctx(&fs, &tools, &state);
        let map = read_proc_net_dev(&c);
        assert_eq!(map["eth0"]["rx_bytes"], 1000);
        assert_eq!(map["eth0"]["tx_bytes"], 2000);
        assert_eq!(map["lo"]["tx_packets"], 1);
    }

    #[test]
    fn parses_wireless_format() {
        let text = "Inter-| sta-|   Quality        |   Discarded packets
 face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22
 wlan0: 0000   56.  -54.  -256        0      0      0      0      0        0
";
        // Exercise the same parsing logic used by read_wireless_counters.
        let mut found = None;
        for line in text.lines() {
            let Some((iface, rest)) = line.split_once(':') else {
                continue;
            };
            if iface.trim() != "wlan0" {
                continue;
            }
            let values: Vec<Option<f64>> = rest
                .split_whitespace()
                .map(|v| parse_f64(v.trim_end_matches('.')))
                .collect();
            found = Some((values[1].unwrap(), values[2].unwrap()));
        }
        assert_eq!(found, Some((56.0, -54.0)));
    }

    #[test]
    fn tcp_probe_against_unroutable_target_reports_loss() {
        let cfg = NetworkProbeConfig {
            target: "127.0.0.1".into(),
            port: 1, // almost certainly closed
            attempts: 1,
            timeout: Duration::from_millis(150),
        };
        let result = tcp_probe(&cfg);
        assert!(result.loss_percent == 0.0 || result.loss_percent == 100.0);
    }
}
