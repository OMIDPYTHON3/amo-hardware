//! AMD GPU backend: amdgpu sysfs/DRM, hwmon and the KFD (ROCm kernel
//! interface) topology.
//!
//! All files are read-only. Nothing here touches `pp_od_clk_voltage` writes,
//! power profiles or any other configuration knob.

use crate::collectors::Ctx;
use crate::fs::ReadOnlyRoot;
use crate::gpu::drm::{active_dpm_clock_mhz, DrmCard};
use crate::models::gpu::GpuDevice;
use crate::models::metric::{Metric, Source, Unit};
use crate::util::parsers::second_field;

/// Map a KFD `gfx_target_version` to its gfx architecture name.
///
/// The encoding is `major * 10000 + minor * 100 + step`, e.g. `100103` is
/// `gfx1013`.
pub fn gfx_name(target_version: u64) -> Option<String> {
    if target_version == 0 {
        return None;
    }
    let major = target_version / 10_000;
    let minor = (target_version / 100) % 100;
    let step = target_version % 100;
    let step_char = if step < 10 {
        char::from(b'0' + step as u8)
    } else {
        char::from(b'a' + (step - 10) as u8)
    };
    let code = format!("gfx{major}{minor}{step_char}");
    let marketing = match code.as_str() {
        "gfx900" => Some("Vega 10 (GCN 5)"),
        "gfx906" => Some("Vega 20 (GCN 5.1)"),
        "gfx908" => Some("CDNA 1 (MI100)"),
        "gfx90a" => Some("CDNA 2 (MI200)"),
        "gfx940" | "gfx941" | "gfx942" => Some("CDNA 3 (MI300)"),
        "gfx1010" => Some("RDNA 1 (Navi 10)"),
        "gfx1011" => Some("RDNA 1 (Navi 12)"),
        "gfx1012" => Some("RDNA 1 (Navi 14)"),
        "gfx1030" => Some("RDNA 2 (Navi 21)"),
        "gfx1031" => Some("RDNA 2 (Navi 22)"),
        "gfx1032" => Some("RDNA 2 (Navi 23)"),
        "gfx1034" => Some("RDNA 2 (Navi 24)"),
        "gfx1035" => Some("RDNA 2 (Rembrandt)"),
        "gfx1100" => Some("RDNA 3 (Navi 31)"),
        "gfx1101" => Some("RDNA 3 (Navi 32)"),
        "gfx1102" => Some("RDNA 3 (Navi 33)"),
        "gfx1103" => Some("RDNA 3 (Phoenix)"),
        "gfx1150" => Some("RDNA 3.5 (Strix Point)"),
        "gfx1200" => Some("RDNA 4 (Navi 48)"),
        "gfx1201" => Some("RDNA 4 (Navi 44)"),
        _ => None,
    };
    Some(match marketing {
        Some(name) => format!("{code} {name}"),
        None => code,
    })
}

/// Architecture string for a card, from KFD when available.
pub fn kfd_architecture(fs: &ReadOnlyRoot, render_minor: Option<u32>) -> Option<String> {
    let minor = render_minor?;
    let nodes = fs.sys_path("class/kfd/kfd/topology/nodes");
    for node in fs.read_dir_opt(&nodes) {
        let text = fs.read_string_opt(&node.join("properties"))?;
        let mut render = None;
        let mut gfx = 0u64;
        for line in text.lines() {
            if let Some((key, value)) = second_field(line) {
                match key {
                    "drm_render_minor" => render = value.parse::<u32>().ok(),
                    "gfx_target_version" => gfx = value.parse::<u64>().unwrap_or(0),
                    _ => {}
                }
            }
        }
        if render == Some(minor) {
            if let Some(name) = gfx_name(gfx) {
                return Some(name);
            }
        }
    }
    None
}

/// Enrich a DRM-discovered AMD device with amdgpu-specific inventory data.
pub fn enrich(ctx: &Ctx, card: &DrmCard, device: &mut GpuDevice) {
    let fs = ctx.fs;
    let dev = &card.device_path;
    device.backends.push("amdgpu-sysfs".into());
    if let Some(arch) = kfd_architecture(fs, card.render_minor) {
        device.architecture = Some(arch);
        device.backends.push("kfd".into());
    }
    device.driver_version = fs.read_trimmed(&fs.sys_path("module/amdgpu/version"));
    device.vbios_version = fs.read_trimmed(&dev.join("vbios_version"));
    if device.model.is_none() {
        device.model = fs.read_trimmed(&dev.join("product_name"));
    }
    if let Some(total) = fs.read_u64(&dev.join("mem_info_vram_total")) {
        device.vram_total = Metric::supported(
            total,
            Unit::Bytes,
            Source::sysfs(dev.join("mem_info_vram_total").display().to_string()),
        );
        if let Some(used) = fs.read_u64(&dev.join("mem_info_vram_used")) {
            device.vram_used = Metric::supported(
                used,
                Unit::Bytes,
                Source::sysfs(dev.join("mem_info_vram_used").display().to_string()),
            );
            device.vram_free = Metric::supported(
                total.saturating_sub(used),
                Unit::Bytes,
                Source::derived("vram_total - vram_used"),
            );
        }
        // AMD APUs report a small VRAM carveout plus a large GTT pool.
        if let Some(gtt) = fs.read_u64(&dev.join("mem_info_gtt_total")) {
            device.gtt_total = Metric::supported(
                gtt,
                Unit::Bytes,
                Source::sysfs(dev.join("mem_info_gtt_total").display().to_string()),
            );
            if total <= 2 * 1024 * 1024 * 1024 && gtt > total {
                device.integrated = Some(true);
            } else {
                device.integrated = Some(false);
            }
        }
    } else if fs.read_u64(&dev.join("mem_info_gtt_total")).is_some() {
        device.integrated = Some(true);
    }
    let mut caps = Vec::new();
    for (cap, file) in [
        ("utilization", "gpu_busy_percent"),
        ("memory_utilization", "mem_busy_percent"),
        ("clocks", "pp_dpm_sclk"),
        ("power_state", "power_dpm_state"),
    ] {
        if dev.join(file).exists() {
            caps.push(cap.to_string());
        }
    }
    for cap in caps {
        if !device.capabilities.contains(&cap) {
            device.capabilities.push(cap);
        }
    }
}

/// Fill AMD telemetry.
pub fn telemetry(ctx: &Ctx, device: &GpuDevice, t: &mut crate::models::gpu::GpuTelemetry) {
    let fs = ctx.fs;
    let Some(card_dir) = device.sysfs_path.as_ref().map(std::path::PathBuf::from) else {
        return;
    };
    let dev = card_dir.join("device");

    if let Some(v) = fs.read_u64(&dev.join("gpu_busy_percent")) {
        t.utilization = Metric::supported(
            v as f64,
            Unit::Percent,
            Source::sysfs(dev.join("gpu_busy_percent").display().to_string()),
        );
    }
    if let Some(v) = fs.read_u64(&dev.join("mem_busy_percent")) {
        t.memory_utilization = Metric::supported(
            v as f64,
            Unit::Percent,
            Source::sysfs(dev.join("mem_busy_percent").display().to_string()),
        );
    }
    if let Some(total) = fs.read_u64(&dev.join("mem_info_vram_total")) {
        t.vram_total = Metric::supported(
            total,
            Unit::Bytes,
            Source::sysfs(dev.join("mem_info_vram_total").display().to_string()),
        );
        if let Some(used) = fs.read_u64(&dev.join("mem_info_vram_used")) {
            t.vram_used = Metric::supported(
                used,
                Unit::Bytes,
                Source::sysfs(dev.join("mem_info_vram_used").display().to_string()),
            );
            t.vram_free = Metric::supported(
                total.saturating_sub(used),
                Unit::Bytes,
                Source::derived("vram_total - vram_used"),
            );
        }
    }
    if let Some(mhz) = active_dpm_clock_mhz(fs, &dev.join("pp_dpm_sclk")) {
        t.core_clock = Metric::supported(
            mhz,
            Unit::Megahertz,
            Source::sysfs(dev.join("pp_dpm_sclk").display().to_string()),
        );
    }
    if let Some(mhz) = active_dpm_clock_mhz(fs, &dev.join("pp_dpm_mclk")) {
        t.memory_clock = Metric::supported(
            mhz,
            Unit::Megahertz,
            Source::sysfs(dev.join("pp_dpm_mclk").display().to_string()),
        );
    }
    t.performance_state = fs
        .read_trimmed(&dev.join("power_dpm_state"))
        .map(|s| {
            Metric::supported(
                s,
                Unit::State,
                Source::sysfs(dev.join("power_dpm_state").display().to_string()),
            )
        })
        .unwrap_or_else(|| {
            Metric::unsupported(
                Unit::State,
                Source::sysfs(dev.join("power_dpm_state").display().to_string()),
            )
        });

    // Throttling status is not exposed through a stable read-only sysfs ABI.
    t.throttling = Metric::unsupported(
        Unit::State,
        Source::sysfs(dev.join("gpu_metrics").display().to_string()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_gfx_versions() {
        assert_eq!(gfx_name(100_103).as_deref(), Some("gfx1013"));
        assert_eq!(
            gfx_name(100_300).as_deref(),
            Some("gfx1030 RDNA 2 (Navi 21)")
        );
        assert_eq!(gfx_name(90_010).as_deref(), Some("gfx90a CDNA 2 (MI200)"));
        assert_eq!(gfx_name(0), None);
    }
}
