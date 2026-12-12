//! `amo-hardware` command line interface.
//!
//! A thin human-readable front-end over the native Rust API. The library
//! returns strongly typed structures; this binary only renders a text report
//! for the terminal. It stays strictly read-only and has no TUI or dashboard.
//!
//! ```text
//! amo-hardware [inventory|snapshot|capabilities|sensors|monitor]
//!              [--elevated-readonly] [--external-tools]
//!              [--interval SECONDS] [--verbose]
//! ```

use amo_hardware::access::AccessPolicy;
use amo_hardware::exec::ExternalTools;
use amo_hardware::models::inventory::Inventory;
use amo_hardware::models::metric::Metric;
use amo_hardware::models::telemetry::Snapshot;
use amo_hardware::HardwareEngine;
use std::fmt::Write as _;
use std::time::Duration;

fn usage() -> &'static str {
    "amo-hardware: read-only Linux hardware detection

USAGE:
    amo-hardware <COMMAND> [OPTIONS]

COMMANDS:
    inventory      Static hardware inventory (default)
    snapshot       One live telemetry snapshot
    capabilities   Available kernel interfaces and backends
    sensors        Sensor inventory
    monitor        Print a snapshot summary every interval

OPTIONS:
    --elevated-readonly   Allow reading root-only kernel files (no privilege escalation)
    --external-tools      Allow allow-listed read-only tools (lspci, iw, smartctl, ...)
    --interval SECONDS    Monitor interval (default 2)
    --verbose             Dump the native Rust structures with Debug
    -h, --help            Show this help
"
}

fn main() {
    let mut command = "inventory".to_string();
    let mut policy = AccessPolicy::normal();
    let mut external = false;
    let mut interval = Duration::from_secs(2);
    let mut verbose = false;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{}", usage());
                return;
            }
            "--elevated-readonly" => policy.allow_elevated_readonly = true,
            "--external-tools" => {
                external = true;
                policy.allow_external_commands = true;
            }
            "--verbose" => verbose = true,
            "--interval" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse::<f64>().ok()) {
                    Some(secs) if secs > 0.0 => interval = Duration::from_secs_f64(secs),
                    _ => {
                        eprintln!("--interval needs a positive number of seconds");
                        std::process::exit(2);
                    }
                }
            }
            other @ ("inventory" | "snapshot" | "capabilities" | "sensors" | "monitor") => {
                command = other.to_string()
            }
            other => {
                eprintln!("unknown argument: {other}\n");
                print!("{}", usage());
                std::process::exit(2);
            }
        }
        i += 1;
    }

    let engine = HardwareEngine::builder()
        .access_policy(policy)
        .external_tools(if external {
            ExternalTools::enabled()
        } else {
            ExternalTools::disabled()
        })
        .build();

    let result = match command.as_str() {
        "inventory" => engine.discover().map(|v| {
            if verbose {
                println!("{v:#?}");
            } else {
                print_text(&render_inventory(&v));
            }
        }),
        "snapshot" => engine.collect().map(|v| {
            if verbose {
                println!("{v:#?}");
            } else {
                print_text(&render_snapshot(&v));
            }
        }),
        "capabilities" => {
            let caps = engine.capabilities();
            if verbose {
                println!("{caps:#?}");
            } else {
                print_text(&render_capabilities(&caps));
            }
            Ok(())
        }
        "sensors" => {
            let sensors = engine.sensors();
            if verbose {
                println!("{sensors:#?}");
            } else {
                print_text(&render_sensors(&sensors));
            }
            Ok(())
        }
        "monitor" => {
            let monitor = engine.monitor(interval);
            loop {
                match monitor.recv() {
                    Ok(snapshot) => {
                        let text = if verbose {
                            format!("{snapshot:#?}")
                        } else {
                            render_snapshot(&snapshot)
                        };
                        if !print_text(&text) {
                            break;
                        }
                    }
                    Err(e) => {
                        eprintln!("monitor stopped: {e}");
                        break;
                    }
                }
            }
            Ok(())
        }
        _ => unreachable!(),
    };

    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

/// Write to stdout; returns false on a closed pipe so long-running commands
/// can stop.
fn print_text(text: &str) -> bool {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    match writeln!(out, "{text}") {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => false,
        Err(e) => {
            eprintln!("error: {e}");
            false
        }
    }
}

/// Render a metric as `value unit` or its availability marker.
fn m<T: std::fmt::Display>(metric: &Metric<T>) -> String {
    match &metric.value {
        Some(v) => {
            let unit = metric.unit.as_str();
            if unit.is_empty() {
                format!("{v}")
            } else {
                format!("{v} {unit}")
            }
        }
        None => format!("<{}>", metric.availability.as_str()),
    }
}

fn opt<T>(value: &Option<T>) -> String
where
    T: std::fmt::Display,
{
    value
        .as_ref()
        .map(|v| v.to_string())
        .unwrap_or_else(|| "-".into())
}

fn render_inventory(inv: &Inventory) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "amo-hardware inventory  (generated {})",
        inv.generated_at
    );
    let _ = writeln!(s, "\nSystem");
    let sys = &inv.system;
    let _ = writeln!(
        s,
        "  OS          {} {}",
        opt(&sys.os_name),
        opt(&sys.os_version)
    );
    let _ = writeln!(s, "  Kernel      {}", opt(&sys.kernel_version));
    let _ = writeln!(s, "  Architecture {}", sys.architecture);
    let _ = writeln!(s, "  Hostname    {}", opt(&sys.hostname));
    let _ = writeln!(s, "  Model       {}", opt(&sys.system_model));
    let _ = writeln!(s, "  SoC         {}", opt(&sys.soc));
    let _ = writeln!(s, "  Raspberry Pi {}", opt(&sys.raspberry_pi));
    let _ = writeln!(s, "  Virtualization {}", opt(&sys.virtualization));
    let _ = writeln!(s, "  Container   {}", opt(&sys.container));
    let _ = writeln!(s, "  Uptime      {}", m(&sys.uptime));

    let cpu = &inv.cpu;
    let _ = writeln!(s, "\nCPU");
    let _ = writeln!(s, "  Vendor      {}", opt(&cpu.vendor));
    let _ = writeln!(s, "  Model       {}", opt(&cpu.model));
    let _ = writeln!(
        s,
        "  Cores       {} physical / {} logical / {} socket(s)",
        opt(&cpu.physical_cores),
        opt(&cpu.logical_threads),
        opt(&cpu.sockets)
    );
    let _ = writeln!(
        s,
        "  Frequency   min {}  max {}  base {}",
        m(&cpu.min_freq),
        m(&cpu.max_freq),
        m(&cpu.base_freq)
    );
    let _ = writeln!(s, "  Microcode   {}", opt(&cpu.microcode));
    for cache in &cpu.caches {
        let _ = writeln!(
            s,
            "  Cache L{} {:<11} {}",
            cache.level,
            cache.kind,
            m(&cache.size)
        );
    }
    for node in &cpu.numa_nodes {
        let _ = writeln!(
            s,
            "  NUMA node {}  cpus {:?}  memory {}",
            node.id,
            node.cpus,
            m(&node.memory_total)
        );
    }
    if !cpu.flags.is_empty() {
        let _ = writeln!(
            s,
            "  Flags       {} ({} total)",
            cpu.flags
                .iter()
                .take(10)
                .cloned()
                .collect::<Vec<_>>()
                .join(" "),
            cpu.flags.len()
        );
    }

    let mem = &inv.memory;
    let _ = writeln!(s, "\nMemory");
    let _ = writeln!(s, "  Total       {}", m(&mem.total));
    let _ = writeln!(s, "  Swap        {}", m(&mem.swap_total));
    let _ = writeln!(s, "  Type        {}", opt(&mem.memory_type));
    let _ = writeln!(s, "  ECC         {}", opt(&mem.error_correction));
    for module in &mem.modules {
        let _ = writeln!(
            s,
            "  Module      {} {} {} {}",
            opt(&module.locator),
            opt(&module.manufacturer),
            m(&module.size),
            opt(&module.memory_type)
        );
    }

    let _ = writeln!(s, "\nGPUs ({})", inv.gpus.len());
    for gpu in &inv.gpus {
        let _ = writeln!(
            s,
            "  [{}] {} {}  driver {}  vram {}  backends {}",
            gpu.vendor.as_str(),
            opt(&gpu.model),
            opt(&gpu.architecture),
            opt(&gpu.driver),
            m(&gpu.vram_total),
            gpu.backends.join(",")
        );
    }

    let _ = writeln!(s, "\nStorage ({})", inv.storage.devices.len());
    for dev in &inv.storage.devices {
        let _ = writeln!(
            s,
            "  {:<10} {:<9} {:>12}  {} {}  [{}]",
            dev.name,
            dev.kind.as_str(),
            m(&dev.capacity),
            opt(&dev.vendor),
            opt(&dev.model),
            dev.mount_points.join(", ")
        );
        if dev.smart.available {
            let _ = writeln!(
                s,
                "             smart: health {} temp {} wear {} hours {}",
                m(&dev.smart.health),
                m(&dev.smart.temperature),
                m(&dev.smart.wear),
                m(&dev.smart.power_on_hours)
            );
        }
    }
    for mount in &inv.storage.mounts {
        let _ = writeln!(
            s,
            "  mount {:<24} {:<8} used {} of {}",
            mount.mount_point,
            mount.fs_type,
            m(&mount.used),
            m(&mount.total)
        );
    }

    let net = &inv.network;
    let _ = writeln!(s, "\nNetwork ({})", net.interfaces.len());
    for iface in &net.interfaces {
        let _ = writeln!(
            s,
            "  {:<10} {:<10} mac {}  link {}  driver {}",
            iface.name,
            format!("{:?}", iface.kind),
            opt(&iface.mac),
            m(&iface.link_speed),
            opt(&iface.driver)
        );
    }
    for wifi in &net.wifi {
        let _ = writeln!(
            s,
            "  wifi {:<8} signal {}  quality {}",
            wifi.name,
            m(&wifi.signal),
            m(&wifi.link_quality)
        );
    }
    for bt in &net.bluetooth {
        let _ = writeln!(
            s,
            "  bluetooth {} {} {}",
            bt.name,
            opt(&bt.address),
            opt(&bt.controller_name)
        );
    }

    let mb = &inv.motherboard;
    let _ = writeln!(s, "\nMotherboard / buses");
    if let Some(dmi) = &mb.dmi {
        let _ = writeln!(
            s,
            "  Board       {} {}",
            opt(&dmi.board_vendor),
            opt(&dmi.board_name)
        );
        let _ = writeln!(
            s,
            "  BIOS        {} {}",
            opt(&dmi.bios_vendor),
            opt(&dmi.bios_version)
        );
    }
    if let Some(chipset) = &mb.chipset {
        let _ = writeln!(
            s,
            "  Chipset     {} {}",
            opt(&chipset.vendor),
            opt(&chipset.model)
        );
    }
    let _ = writeln!(s, "  PCI devices {}", mb.pci_devices.len());
    let _ = writeln!(s, "  USB devices {}", mb.usb_devices.len());
    for display in &mb.displays {
        let _ = writeln!(
            s,
            "  Display     {} {} {}  {}",
            display.connector,
            opt(&display.manufacturer),
            opt(&display.model),
            opt(&display.preferred_mode)
        );
    }
    for audio in &mb.audio_devices {
        let _ = writeln!(s, "  Audio       {} {}", audio.card, opt(&audio.name));
    }

    let _ = writeln!(s, "\nSensors ({})", inv.sensors.hwmon.len());
    for chip in &inv.sensors.hwmon {
        let _ = writeln!(
            s,
            "  hwmon{} {:<16} {:?}  {} inputs",
            chip.index,
            chip.name,
            chip.category,
            chip.sensors.len()
        );
    }
    for zone in &inv.sensors.thermal_zones {
        let _ = writeln!(
            s,
            "  thermal_zone{} {:<15} {}",
            zone.index,
            opt(&zone.kind),
            m(&zone.temperature)
        );
    }

    let _ = writeln!(s, "\nPower");
    for supply in &inv.power.supplies {
        let _ = writeln!(s, "  Supply {} {:?}", supply.name, supply.kind);
    }
    for domain in &inv.power.domains {
        let _ = writeln!(s, "  Powercap {}", domain.name);
    }

    let caps = &inv.capabilities;
    let _ = writeln!(s, "\nCapabilities");
    let _ = writeln!(
        s,
        "  Elevated process: {}  elevated reads allowed: {}",
        caps.elevated, caps.elevated_reads_allowed
    );
    let available: Vec<String> = caps
        .interfaces
        .iter()
        .filter(|(_, v)| v.is_available())
        .map(|(k, _)| k.clone())
        .collect();
    let _ = writeln!(s, "  Available interfaces: {}", available.join(", "));
    for vendor in &caps.gpu_vendors {
        let _ = writeln!(
            s,
            "  GPU vendor {:<10} {:?}  [{}]",
            vendor.vendor,
            vendor.status,
            vendor.backends.join(",")
        );
    }
    if !inv.errors.is_empty() {
        let _ = writeln!(s, "\nErrors");
        for error in &inv.errors {
            let _ = writeln!(s, "  {}: {}", error.backend, error.message);
        }
    }
    s
}

fn render_snapshot(snap: &Snapshot) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "amo-hardware snapshot  ({})", snap.captured_at);
    let _ = writeln!(
        s,
        "  uptime {}  load {:?}",
        m(&snap.system.uptime),
        snap.system.load_average
    );
    let _ = writeln!(s, "\nCPU  usage {}", m(&snap.cpu.usage));
    for core in &snap.cpu.cores {
        let _ = writeln!(
            s,
            "  cpu{:<3} usage {:>8}  freq {:>8}  temp {}",
            core.id,
            m(&core.usage),
            m(&core.frequency),
            m(&core.temperature)
        );
    }
    let _ = writeln!(
        s,
        "  package temp {}  power {}  PL1 {}  PL2 {}",
        m(&snap.cpu.package_temperature),
        m(&snap.cpu.package_power),
        m(&snap.cpu.pl1),
        m(&snap.cpu.pl2)
    );
    let _ = writeln!(
        s,
        "  governor {}  throttled {}",
        opt(&snap.cpu.throttling.governor),
        m(&snap.cpu.throttling.throttled)
    );

    let mem = &snap.memory;
    let _ = writeln!(
        s,
        "\nMemory  used {} / {}  available {}  swap {} / {}",
        m(&mem.used),
        m(&mem.total),
        m(&mem.available),
        m(&mem.swap_used),
        m(&mem.swap_total)
    );

    for gpu in &snap.gpus {
        let _ = writeln!(
            s,
            "\nGPU {} {}  util {}  mem-util {}  vram {} / {}  clock {}  temp {}  power {}  fan {}",
            gpu.vendor.as_str(),
            opt(&gpu.model),
            m(&gpu.utilization),
            m(&gpu.memory_utilization),
            m(&gpu.vram_used),
            m(&gpu.vram_total),
            m(&gpu.core_clock),
            m(&gpu.temperature),
            m(&gpu.power),
            m(&gpu.fan_rpm)
        );
    }

    let _ = writeln!(s, "\nStorage ({})", snap.storage.len());
    for dev in &snap.storage {
        let _ = writeln!(
            s,
            "  {:<10} read {:>8}  write {:>8}  iops r/w {:>6}/{:<6}  latency r/w {} / {}  busy {}  temp {}",
            dev.name,
            m(&dev.read_throughput),
            m(&dev.write_throughput),
            m(&dev.read_iops),
            m(&dev.write_iops),
            m(&dev.read_latency),
            m(&dev.write_latency),
            m(&dev.utilization),
            m(&dev.temperature)
        );
    }

    let _ = writeln!(s, "\nNetwork ({})", snap.network.len());
    for net in &snap.network {
        let _ = writeln!(
            s,
            "  {:<10} down {:>10}  up {:>10}  rx {}  tx {}  errors {}/{}  signal {}",
            net.name,
            m(&net.download_rate),
            m(&net.upload_rate),
            m(&net.rx_bytes),
            m(&net.tx_bytes),
            m(&net.rx_errors),
            m(&net.tx_errors),
            m(&net.signal)
        );
    }

    let _ = writeln!(s, "\nSensors ({})", snap.sensors.len());
    for sensor in &snap.sensors {
        let _ = writeln!(
            s,
            "  {:<24} {:<16} {}",
            sensor.id,
            sensor.label.clone().unwrap_or_else(|| sensor.chip.clone()),
            m(&sensor.value)
        );
    }

    let _ = writeln!(s, "\nPower");
    for supply in &snap.power.supplies {
        let _ = writeln!(
            s,
            "  {} {:?}  capacity {}  status {}  power {}  online {}",
            supply.name,
            supply.kind,
            m(&supply.capacity),
            opt(&supply.status),
            m(&supply.power),
            m(&supply.online)
        );
    }
    for domain in &snap.power.domains {
        let _ = writeln!(
            s,
            "  powercap {}  power {}  limit0 {}  limit1 {}",
            domain.name,
            m(&domain.power),
            m(&domain.limit_0),
            m(&domain.limit_1)
        );
    }

    if !snap.errors.is_empty() {
        let _ = writeln!(s, "\nErrors");
        for error in &snap.errors {
            let _ = writeln!(s, "  {}: {}", error.backend, error.message);
        }
    }
    s
}

fn render_capabilities(caps: &amo_hardware::capabilities::Capabilities) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "amo-hardware capabilities");
    let _ = writeln!(
        s,
        "  elevated process: {}  elevated reads allowed: {}",
        caps.elevated, caps.elevated_reads_allowed
    );
    let _ = writeln!(s, "\nKernel interfaces");
    for (name, status) in &caps.interfaces {
        let _ = writeln!(s, "  {name:<24} {status:?}");
    }
    let _ = writeln!(s, "\nBackends");
    for backend in &caps.backends {
        let _ = writeln!(
            s,
            "  {:<22} {:<10} {:?}",
            backend.id, backend.category, backend.status
        );
    }
    let _ = writeln!(s, "\nGPU vendors");
    for vendor in &caps.gpu_vendors {
        let _ = writeln!(
            s,
            "  {:<10} {:?}  [{}]",
            vendor.vendor,
            vendor.status,
            vendor.backends.join(",")
        );
    }
    let _ = writeln!(s, "\nExternal tools");
    for tool in &caps.external_tools {
        let _ = writeln!(
            s,
            "  {:<10} {:?}  {}",
            tool.tool,
            tool.status,
            tool.path.clone().unwrap_or_default()
        );
    }
    s
}

fn render_sensors(sensors: &amo_hardware::models::sensors::SensorInventory) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "amo-hardware sensors");
    for chip in &sensors.hwmon {
        let _ = writeln!(
            s,
            "\nhwmon{} {} ({:?})  {}",
            chip.index, chip.name, chip.category, chip.path
        );
        for sensor in &chip.sensors {
            let _ = writeln!(
                s,
                "  {:<16} {:<12} {:<10} max {}  crit {}",
                sensor.id,
                sensor.label.clone().unwrap_or_default(),
                format!("{:?}", sensor.kind),
                m(&sensor.max),
                m(&sensor.crit)
            );
        }
    }
    for zone in &sensors.thermal_zones {
        let _ = writeln!(
            s,
            "\nthermal_zone{} {}  temp {}",
            zone.index,
            opt(&zone.kind),
            m(&zone.temperature)
        );
        for trip in &zone.trip_points {
            let _ = writeln!(
                s,
                "  trip{} {} {}",
                trip.index,
                opt(&trip.kind),
                m(&trip.temperature)
            );
        }
    }
    s
}
