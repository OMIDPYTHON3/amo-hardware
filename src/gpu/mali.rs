//! ARM Mali backend (Bifrost/Valhall via kbase or Panfrost) using device tree
//! and devfreq.

use crate::collectors::Ctx;
use crate::devicetree::Devicetree;
use crate::gpu::drm::DrmCard;
use crate::models::gpu::GpuDevice;
use crate::models::metric::{Metric, Source, Unit};
use std::path::{Path, PathBuf};

/// Identify the Mali GPU model from compatible strings.
pub fn model_from_compatible(compatible: &[String]) -> Option<String> {
    let specific = [
        ("arm,mali-g710", "ARM Mali-G710"),
        ("arm,mali-g610", "ARM Mali-G610"),
        ("arm,mali-g510", "ARM Mali-G510"),
        ("arm,mali-g310", "ARM Mali-G310"),
        ("arm,mali-g78", "ARM Mali-G78"),
        ("arm,mali-g77", "ARM Mali-G77"),
        ("arm,mali-g76", "ARM Mali-G76"),
        ("arm,mali-g72", "ARM Mali-G72"),
        ("arm,mali-g71", "ARM Mali-G71"),
        ("arm,mali-g52", "ARM Mali-G52"),
        ("arm,mali-g51", "ARM Mali-G51"),
        ("arm,mali-t860", "ARM Mali-T860"),
        ("arm,mali-t760", "ARM Mali-T760"),
        ("rockchip,rk3399-mali", "ARM Mali-T860 (RK3399)"),
        ("arm,mali-bifrost", "ARM Mali (Bifrost)"),
        ("arm,mali-valhall", "ARM Mali (Valhall)"),
        ("arm,mali-utgard", "ARM Mali (Utgard)"),
        ("arm,mali-midgard", "ARM Mali (Midgard)"),
    ];
    for c in compatible {
        let c = c.to_ascii_lowercase();
        for (prefix, name) in specific {
            if c == prefix || c.starts_with(&format!("{prefix}-")) {
                return Some(name.to_string());
            }
        }
        if c.contains("mali") || c.contains("panfrost") {
            return Some("ARM Mali".to_string());
        }
    }
    None
}

/// Enrich a DRM card that belongs to a Mali GPU.
pub fn enrich(ctx: &Ctx, card: &DrmCard, device: &mut GpuDevice) {
    let dt = Devicetree::new(ctx.fs);
    let mut compatible = card.compatible.clone();
    if compatible.is_empty() {
        compatible = card
            .of_node
            .as_deref()
            .map(|n| {
                ctx.fs
                    .read_bytes_opt(&n.join("compatible"))
                    .map(|b| crate::util::parsers::nul_strings(&b))
                    .unwrap_or_default()
            })
            .unwrap_or_default();
    }
    // The GPU node may not be the DRM device's own node; search the tree.
    if model_from_compatible(&compatible).is_none() {
        for node in dt.find_compatible("mali") {
            compatible.extend(node.compatible);
        }
    }
    if let Some(model) = model_from_compatible(&compatible) {
        device.model = Some(model.clone());
        device.architecture = Some(if model.contains("Bifrost") || model.contains("Valhall") {
            "ARM Mali".to_string()
        } else {
            model
        });
    }
    device.integrated = Some(true);
    let driver = card.driver.clone().unwrap_or_else(|| "mali".into());
    device.backends.push(format!("{driver}-devicetree"));
    device.driver_version = ctx
        .fs
        .read_trimmed(&ctx.fs.sys_path(format!("module/{driver}/version")));
    if !devfreq_dirs(ctx).is_empty() {
        device.capabilities.push("frequency".into());
    }
}

/// Mali devfreq directories.
pub fn devfreq_dirs(ctx: &Ctx) -> Vec<PathBuf> {
    ctx.fs
        .read_dir_opt(&ctx.fs.sys_path("class/devfreq"))
        .into_iter()
        .filter(|dir| {
            let name = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            name.contains("mali") || name.contains("gpu")
        })
        .collect()
}

fn read_hz_mhz(ctx: &Ctx, path: &Path) -> Option<u64> {
    ctx.fs.read_u64(path).map(|hz| hz / 1_000_000)
}

/// Fill Mali telemetry.
pub fn telemetry(ctx: &Ctx, _device: &GpuDevice, t: &mut crate::models::gpu::GpuTelemetry) {
    let dirs = devfreq_dirs(ctx);
    if let Some(dir) = dirs.first() {
        t.core_clock = match read_hz_mhz(ctx, &dir.join("cur_freq")) {
            Some(mhz) => Metric::supported(
                mhz,
                Unit::Megahertz,
                Source::sysfs(dir.join("cur_freq").display().to_string()),
            ),
            None => Metric::unsupported(
                Unit::Megahertz,
                Source::sysfs(dir.join("cur_freq").display().to_string()),
            ),
        };
        t.memory_clock = Metric::unsupported(
            Unit::Megahertz,
            Source::sysfs(dir.join("cur_freq").display().to_string()),
        );
        // Utilization is only available when the driver exposes it.
        let mut util = None;
        for candidate in ["gpu_busy_percent", "utilisation", "load", "busy_time"] {
            if let Some(v) = ctx.fs.read_f64(&dir.join(candidate)) {
                util = Some((v, dir.join(candidate)));
                break;
            }
        }
        match util {
            Some((v, path)) => {
                t.utilization =
                    Metric::supported(v, Unit::Percent, Source::sysfs(path.display().to_string()))
            }
            None => {
                t.utilization =
                    Metric::unsupported(Unit::Percent, Source::sysfs(dir.display().to_string()))
            }
        }
    }
    t.throttling = Metric::unsupported(Unit::State, Source::sysfs("/sys/class/thermal"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_models() {
        assert_eq!(
            model_from_compatible(&["arm,mali-g710".into()]).as_deref(),
            Some("ARM Mali-G710")
        );
        assert_eq!(
            model_from_compatible(&["rockchip,rk3399-mali".into()]).as_deref(),
            Some("ARM Mali-T860 (RK3399)")
        );
        assert_eq!(
            model_from_compatible(&["arm,mali-bifrost".into()]).as_deref(),
            Some("ARM Mali (Bifrost)")
        );
        assert_eq!(model_from_compatible(&["brcm,2711-v3d".into()]), None);
    }
}
