//! System collector: distribution, kernel, architecture, uptime,
//! virtualization and platform identification.

use crate::collectors::Ctx;
use crate::models::metric::{Metric, Source, Unit};
use crate::models::system::{InterfaceStatus, SystemInfo, SystemTelemetry};
use crate::util::parsers::{first_token, parse_f64, parse_u64};
use crate::util::time::Timestamp;
use std::collections::BTreeMap;

const CATEGORY: &str = "system";

/// Collect static system information.
pub fn collect_inventory(ctx: &Ctx) -> SystemInfo {
    let fs = ctx.fs;
    let os = read_os_release(ctx);
    let kernel_version = fs
        .read_trimmed(&fs.proc_path("sys/kernel/osrelease"))
        .or_else(|| fs.read_trimmed(&fs.proc_path("version")));
    let kernel_build = fs.read_trimmed(&fs.proc_path("version"));
    let hostname = fs
        .read_trimmed(&fs.proc_path("sys/kernel/hostname"))
        .or_else(|| fs.read_trimmed(&fs.proc_path("hostname")))
        .or_else(|| fs.read_trimmed(&fs.etc_path("hostname")));
    let dmi_vendor = fs.read_trimmed(&fs.sys_path("class/dmi/id/sys_vendor"));
    let dmi_product = fs.read_trimmed(&fs.sys_path("class/dmi/id/product_name"));
    let dt_model = device_tree_string(ctx, "model");
    let compatible = device_tree_strings(ctx, "compatible");
    let soc = compatible
        .iter()
        .find_map(|c| soc_name_known(c))
        .or_else(|| compatible.iter().find_map(|c| soc_name(c)));
    let raspberry_pi = if dt_model
        .as_deref()
        .is_some_and(|m| m.starts_with("Raspberry Pi"))
        || compatible.iter().any(|c| c.starts_with("raspberrypi,"))
    {
        Some(true)
    } else {
        None
    };
    let virt = detect_virtualization(ctx, dmi_vendor.as_deref(), dmi_product.as_deref());
    let system_model = dmi_product.clone().or_else(|| dt_model.clone());

    let uptime = read_uptime(ctx)
        .unwrap_or_else(|| Metric::unavailable(Unit::Seconds, Source::procfs("/proc/uptime")));
    let _ = CATEGORY;

    SystemInfo {
        os_name: os.get("NAME").cloned(),
        os_version: os.get("VERSION_ID").cloned(),
        os_id: os.get("ID").cloned(),
        os_pretty_name: os.get("PRETTY_NAME").cloned(),
        kernel_version,
        kernel_build,
        architecture: SystemInfo::current_architecture(),
        hostname,
        system_vendor: dmi_vendor,
        system_model,
        device_tree_model: dt_model,
        device_tree_compatible: compatible,
        soc,
        raspberry_pi,
        uptime,
        virtualization: virt.virtualization,
        hypervisor: virt.hypervisor,
        container: virt.container,
        kernel_cmdline: fs.read_trimmed(&fs.proc_path("cmdline")),
        boot_id: fs.read_trimmed(&fs.proc_path("sys/kernel/random/boot_id")),
        kernel_modules: fs
            .read_string_opt(&fs.proc_path("modules"))
            .map(|text| {
                text.lines()
                    .filter_map(|l| first_token(l).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Collect system telemetry (uptime, load, boot time).
pub fn collect_telemetry(ctx: &Ctx) -> SystemTelemetry {
    let fs = ctx.fs;
    let uptime_text = fs.read_string_opt(&fs.proc_path("uptime"));
    let (uptime, idle) = match uptime_text.as_deref() {
        Some(text) => {
            let mut it = text.split_whitespace();
            let up = it.next().and_then(parse_f64);
            let id = it.next().and_then(parse_f64);
            match (up, id) {
                (Some(up), Some(id)) => (
                    Metric::supported(up, Unit::Seconds, Source::procfs("/proc/uptime")),
                    Metric::supported(id, Unit::Seconds, Source::procfs("/proc/uptime")),
                ),
                _ => (
                    Metric::unavailable(Unit::Seconds, Source::procfs("/proc/uptime")),
                    Metric::unavailable(Unit::Seconds, Source::procfs("/proc/uptime")),
                ),
            }
        }
        None => (
            Metric::unsupported(Unit::Seconds, Source::procfs("/proc/uptime")),
            Metric::unsupported(Unit::Seconds, Source::procfs("/proc/uptime")),
        ),
    };

    let load = fs.read_string_opt(&fs.proc_path("loadavg"));
    let (load_average, processes) = match load.as_deref() {
        Some(text) => {
            let mut it = text.split_whitespace();
            let one = it.next().and_then(parse_f64);
            let five = it.next().and_then(parse_f64);
            let fifteen = it.next().and_then(parse_f64);
            let procs = it.next().and_then(|p| {
                let (run, total) = p.split_once('/')?;
                Some((run.parse().ok()?, total.parse().ok()?))
            });
            match (one, five, fifteen) {
                (Some(a), Some(b), Some(c)) => (Some([a, b, c]), procs),
                _ => (None, procs),
            }
        }
        None => (None, None),
    };

    let boot_time = fs.read_string_opt(&fs.proc_path("stat")).and_then(|text| {
        text.lines().find_map(|l| {
            l.strip_prefix("btime ")
                .and_then(parse_u64)
                .map(|s| Timestamp::from_unix_ms(s.saturating_mul(1000)))
        })
    });

    SystemTelemetry {
        uptime,
        idle,
        load_average,
        processes,
        boot_time,
    }
}

fn read_os_release(ctx: &Ctx) -> BTreeMap<String, String> {
    ctx.fs
        .read_string_opt(&ctx.fs.etc_path("os-release"))
        .map(|text| parse_os_release(&text))
        .unwrap_or_default()
}

fn parse_os_release(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim().trim_matches('"').trim_matches('\'');
            map.insert(k.trim().to_string(), v.to_string());
        }
    }
    map
}

fn read_uptime(ctx: &Ctx) -> Option<Metric<f64>> {
    ctx.fs
        .read_string_opt(&ctx.fs.proc_path("uptime"))
        .and_then(|t| t.split_whitespace().next().and_then(parse_f64))
        .map(|v| Metric::supported(v, Unit::Seconds, Source::procfs("/proc/uptime")))
}

fn device_tree_string(ctx: &Ctx, prop: &str) -> Option<String> {
    for path in [
        ctx.fs.sys_path(format!("firmware/devicetree/base/{prop}")),
        ctx.fs.proc_path(format!("device-tree/{prop}")),
    ] {
        if let Some(bytes) = ctx.fs.read_bytes_opt(&path) {
            let s = String::from_utf8_lossy(&bytes);
            let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn device_tree_strings(ctx: &Ctx, prop: &str) -> Vec<String> {
    for path in [
        ctx.fs.sys_path(format!("firmware/devicetree/base/{prop}")),
        ctx.fs.proc_path(format!("device-tree/{prop}")),
    ] {
        if let Some(bytes) = ctx.fs.read_bytes_opt(&path) {
            return crate::util::parsers::nul_strings(&bytes);
        }
    }
    Vec::new()
}

struct VirtInfo {
    virtualization: Option<String>,
    hypervisor: Option<String>,
    container: Option<String>,
}

fn detect_virtualization(
    ctx: &Ctx,
    dmi_vendor: Option<&str>,
    dmi_product: Option<&str>,
) -> VirtInfo {
    let container = detect_container(ctx);
    if container.is_some() {
        return VirtInfo {
            virtualization: None,
            hypervisor: None,
            container,
        };
    }
    let hay = format!(
        "{} {}",
        dmi_vendor.unwrap_or_default(),
        dmi_product.unwrap_or_default()
    )
    .to_ascii_lowercase();
    let cpuinfo = ctx
        .fs
        .read_string_opt(&ctx.fs.proc_path("cpuinfo"))
        .unwrap_or_default();
    let hypervisor_flag = cpuinfo
        .split_whitespace()
        .any(|w| w == "hypervisor" || w == "Hypervisor");
    let sys_hypervisor = ctx.fs.read_trimmed(&ctx.fs.sys_path("hypervisor/type"));

    let virt = if hay.contains("kvm") {
        Some("kvm")
    } else if hay.contains("vmware") {
        Some("vmware")
    } else if hay.contains("virtualbox") || hay.contains("innotek") {
        Some("virtualbox")
    } else if hay.contains("xen") || sys_hypervisor.as_deref() == Some("xen") {
        Some("xen")
    } else if hay.contains("microsoft corporation") && hay.contains("virtual") {
        Some("hyperv")
    } else if hay.contains("parallels") {
        Some("parallels")
    } else if hay.contains("qemu") || hay.contains("bochs") {
        Some("qemu")
    } else if hay.contains("amazon ec2") {
        Some("amazon")
    } else if hay.contains("google compute engine") {
        Some("google")
    } else if hay.contains("openstack") {
        Some("openstack")
    } else if hypervisor_flag || sys_hypervisor.is_some() {
        Some("hypervisor")
    } else {
        None
    };

    let hypervisor = match virt {
        Some("kvm") => Some("KVM".to_string()),
        Some("vmware") => Some("VMware".to_string()),
        Some("virtualbox") => Some("VirtualBox".to_string()),
        Some("xen") => Some("Xen".to_string()),
        Some("hyperv") => Some("Hyper-V".to_string()),
        Some("parallels") => Some("Parallels".to_string()),
        Some("qemu") => Some("QEMU".to_string()),
        Some("amazon") => Some("Amazon Nitro".to_string()),
        Some("google") => Some("Google Compute Engine".to_string()),
        Some("openstack") => Some("OpenStack".to_string()),
        Some("hypervisor") => sys_hypervisor
            .clone()
            .or_else(|| Some("unknown".to_string())),
        _ => None,
    };

    VirtInfo {
        virtualization: virt.map(str::to_string),
        hypervisor,
        container: None,
    }
}

fn detect_container(ctx: &Ctx) -> Option<String> {
    if let Some(text) = ctx.fs.read_trimmed(&ctx.fs.run_path("systemd/container")) {
        if !text.is_empty() {
            return Some(text);
        }
    }
    for path in [
        ctx.fs.proc_path("1/cgroup"),
        ctx.fs.proc_path("self/cgroup"),
    ] {
        if let Some(text) = ctx.fs.read_string_opt(&path) {
            let text = text.to_ascii_lowercase();
            for marker in [
                "kubepods",
                "docker",
                "podman",
                "containerd",
                "lxc",
                "libpod",
            ] {
                if text.contains(marker) {
                    return Some(marker.to_string());
                }
            }
        }
    }
    None
}

/// Identify a SoC from a device-tree compatible string.
pub fn soc_name(compatible: &str) -> Option<String> {
    soc_name_known(compatible).or_else(|| {
        // Generic "vendor,chip" prettification. Board-level compatibles such as
        // "raspberrypi,4-model-b" describe the board, not the SoC.
        let (vendor, chip) = compatible.split_once(',')?;
        if vendor.is_empty() || chip.is_empty() || matches!(vendor, "raspberrypi" | "simple-bus") {
            return None;
        }
        Some(format!("{vendor} {chip}"))
    })
}

/// Identify a SoC from the built-in known-SoC table only.
pub fn soc_name_known(compatible: &str) -> Option<String> {
    let known = [
        ("brcm,bcm2712", "Broadcom BCM2712"),
        ("brcm,bcm2711", "Broadcom BCM2711"),
        ("brcm,bcm2837", "Broadcom BCM2837"),
        ("brcm,bcm2836", "Broadcom BCM2836"),
        ("brcm,bcm2835", "Broadcom BCM2835"),
        ("rockchip,rk3588", "Rockchip RK3588"),
        ("rockchip,rk3399", "Rockchip RK3399"),
        ("rockchip,rk3568", "Rockchip RK3568"),
        ("rockchip,rk3566", "Rockchip RK3566"),
        ("rockchip,rk3328", "Rockchip RK3328"),
        ("qcom,sm8550", "Qualcomm Snapdragon 8 Gen 2 (SM8550)"),
        ("qcom,sm8450", "Qualcomm Snapdragon 8 Gen 1 (SM8450)"),
        ("qcom,sm8250", "Qualcomm Snapdragon 865 (SM8250)"),
        ("qcom,sm8150", "Qualcomm Snapdragon 855 (SM8150)"),
        ("qcom,sdm845", "Qualcomm Snapdragon 845 (SDM845)"),
        ("qcom,msm8998", "Qualcomm Snapdragon 835 (MSM8998)"),
        ("mediatek,mt8195", "MediaTek MT8195"),
        ("mediatek,mt8183", "MediaTek MT8183"),
        ("mediatek,mt8395", "MediaTek MT8395"),
        ("allwinner,sun50i-h616", "Allwinner H616"),
        ("allwinner,sun50i-h6", "Allwinner H6"),
        ("allwinner,sun50i-a64", "Allwinner A64"),
        ("amlogic,meson-g12b", "Amlogic G12B"),
        ("amlogic,meson-gxl", "Amlogic GXL"),
        ("nvidia,tegra234", "NVIDIA Tegra234"),
        ("nvidia,tegra194", "NVIDIA Tegra194"),
        ("apple,t8103", "Apple M1"),
        ("apple,t6000", "Apple M1 Pro/Max"),
        ("apple,t8112", "Apple M2"),
        ("apple,t6020", "Apple M2 Pro/Max"),
        ("marvell,armada", "Marvell Armada"),
        ("fsl,imx8mm", "NXP i.MX8M Mini"),
        ("fsl,imx8mp", "NXP i.MX8M Plus"),
    ];
    for (prefix, name) in known {
        if compatible.starts_with(prefix) {
            return Some(name.to_string());
        }
    }
    None
}

/// Interface status helper used by the system collector.
pub fn interface_status(ctx: &Ctx, path: &std::path::Path) -> InterfaceStatus {
    if !path.exists() {
        return InterfaceStatus::Absent;
    }
    match ctx.fs.probe(path) {
        Ok(()) => InterfaceStatus::Available,
        Err(e) => match e.kind() {
            std::io::ErrorKind::PermissionDenied => InterfaceStatus::PermissionDenied,
            _ => InterfaceStatus::Error(e.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_os_release() {
        let text = "NAME=\"Ubuntu\"\nID=ubuntu\nVERSION_ID=\"24.04\"\n# comment\n";
        let map = parse_os_release(text);
        assert_eq!(map.get("NAME").map(String::as_str), Some("Ubuntu"));
        assert_eq!(map.get("VERSION_ID").map(String::as_str), Some("24.04"));
    }

    #[test]
    fn identifies_raspberry_pi_soc() {
        assert_eq!(
            soc_name("brcm,bcm2711").as_deref(),
            Some("Broadcom BCM2711")
        );
        assert_eq!(
            soc_name("qcom,sm8250").as_deref(),
            Some("Qualcomm Snapdragon 865 (SM8250)")
        );
        assert_eq!(soc_name("vendor,chip").as_deref(), Some("vendor chip"));
        assert_eq!(soc_name("novendor"), None);
    }
}
