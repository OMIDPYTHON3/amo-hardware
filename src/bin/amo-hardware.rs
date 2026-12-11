//! `amo-hardware` command line interface.
//!
//! This is a thin JSON front-end over the library, useful for the release
//! binaries. It stays strictly read-only and has no TUI or dashboard.
//!
//! ```text
//! amo-hardware [inventory|snapshot|capabilities|sensors|monitor]
//!              [--elevated-readonly] [--external-tools]
//!              [--interval SECONDS] [--compact]
//! ```

use amo_hardware::access::AccessPolicy;
use amo_hardware::exec::ExternalTools;
use amo_hardware::HardwareEngine;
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
    monitor        Stream snapshots as JSON lines

OPTIONS:
    --elevated-readonly   Allow reading root-only kernel files (no privilege escalation)
    --external-tools      Allow allow-listed read-only tools (lspci, iw, smartctl, ...)
    --interval SECONDS    Monitor interval (default 2)
    --compact             Compact JSON instead of pretty JSON
    -h, --help            Show this help
"
}

fn main() {
    let mut command = "inventory".to_string();
    let mut policy = AccessPolicy::normal();
    let mut external = false;
    let mut interval = Duration::from_secs(2);
    let mut pretty = true;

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
            "--compact" => pretty = false,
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
        "inventory" => engine
            .discover()
            .and_then(|v| print_json(&v, pretty).map(|_| ())),
        "snapshot" => engine
            .collect()
            .and_then(|v| print_json(&v, pretty).map(|_| ())),
        "capabilities" => print_json(&engine.capabilities(), pretty).map(|_| ()),
        "sensors" => print_json(&engine.sensors(), pretty).map(|_| ()),
        "monitor" => {
            let monitor = engine.monitor(interval);
            loop {
                match monitor.recv() {
                    Ok(snapshot) => {
                        // Stop cleanly when the consumer closes the pipe.
                        if !print_json(&snapshot, pretty).unwrap_or(false) {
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
        let doc = amo_hardware::serialization::ErrorDocument::new(&e);
        eprintln!(
            "{}",
            serde_json::to_string_pretty(&doc).unwrap_or_else(|_| e.to_string())
        );
        std::process::exit(1);
    }
}

/// Print a JSON document. Returns `false` when stdout is closed (broken pipe),
/// so long-running commands can stop instead of spinning.
fn print_json<T: serde::Serialize>(value: &T, pretty: bool) -> amo_hardware::Result<bool> {
    let json = if pretty {
        serde_json::to_string_pretty(value)?
    } else {
        serde_json::to_string(value)?
    };
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    match writeln!(out, "{json}") {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(false),
        Err(e) => Err(amo_hardware::Error::io("<stdout>", e)),
    }
}
