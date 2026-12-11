//! Qualcomm Adreno backend: KGSL sysfs and device tree.

use crate::collectors::Ctx;
use crate::gpu::drm::DrmCard;
use crate::models::gpu::GpuDevice;
use crate::models::metric::{Metric, Source, Unit};
use std::path::PathBuf;

/// KGSL 3D device directory.
pub fn kgsl_dir(ctx: &Ctx) -> PathBuf {
    ctx.fs.sys_path("class/kgsl/kgsl-3d0")
}

/// Identify the Adreno model from compatible strings (`qcom,adreno-630.2`).
pub fn model_from_compatible(compatible: &[String]) -> Option<String> {
    for c in compatible {
        let c = c.to_ascii_lowercase();
        if let Some(rest) = c.strip_prefix("qcom,adreno-") {
            let number = rest.split('.').next().unwrap_or(rest);
            return Some(format!("Qualcomm Adreno {number}"));
        }
        if c == "qcom,adreno" {
            return Some("Qualcomm Adreno".to_string());
        }
    }
    None
}

/// Enrich a DRM card that belongs to an Adreno GPU.
pub fn enrich(ctx: &Ctx, card: &DrmCard, device: &mut GpuDevice) {
    let fs = ctx.fs;
    let kgsl = kgsl_dir(ctx);
    let mut compatible = card.compatible.clone();
    if compatible.is_empty() {
        if let Some(node) = card.of_node.as_deref() {
            if let Some(bytes) = fs.read_bytes_opt(&node.join("compatible")) {
                compatible = crate::util::parsers::nul_strings(&bytes);
            }
        }
    }
    if let Some(model) = fs
        .read_trimmed(&kgsl.join("gpu_model"))
        .or_else(|| model_from_compatible(&compatible))
    {
        device.model = Some(model.clone());
        device.architecture = Some(if model.contains("Adreno") {
            model
        } else {
            format!("Qualcomm {model}")
        });
    }
    device.integrated = Some(true);
    device.backends.push("kgsl".into());
    device.driver_version = fs
        .read_trimmed(&fs.sys_path("module/msm/version"))
        .or_else(|| fs.read_trimmed(&fs.sys_path("module/kgsl/version")));
    if kgsl.join("devfreq/cur_freq").exists() || kgsl.join("gpuclk").exists() {
        device.capabilities.push("frequency".into());
    }
    if kgsl.join("gpu_busy_percentage").exists() {
        device.capabilities.push("utilization".into());
    }
}

/// Fill Adreno telemetry.
pub fn telemetry(ctx: &Ctx, _device: &GpuDevice, t: &mut crate::models::gpu::GpuTelemetry) {
    let fs = ctx.fs;
    let kgsl = kgsl_dir(ctx);
    let hz_to_mhz = |hz: u64| hz / 1_000_000;
    let freq_path = [kgsl.join("devfreq/cur_freq"), kgsl.join("gpuclk")]
        .into_iter()
        .find(|p| p.exists());
    t.core_clock = match freq_path {
        Some(p) => match fs.read_u64(&p) {
            Some(hz) => Metric::supported(
                hz_to_mhz(hz),
                Unit::Megahertz,
                Source::sysfs(p.display().to_string()),
            ),
            None => Metric::unavailable(Unit::Megahertz, Source::sysfs(p.display().to_string())),
        },
        None => Metric::unsupported(Unit::Megahertz, Source::sysfs(kgsl.display().to_string())),
    };
    t.memory_clock =
        Metric::unsupported(Unit::Megahertz, Source::sysfs(kgsl.display().to_string()));
    t.utilization = match fs.read_trimmed(&kgsl.join("gpu_busy_percentage")) {
        Some(text) => {
            let number: String = text
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            match number.parse::<f64>() {
                Ok(v) => Metric::supported(
                    v,
                    Unit::Percent,
                    Source::sysfs(kgsl.join("gpu_busy_percentage").display().to_string()),
                ),
                Err(_) => Metric::error(
                    "unparsable utilization",
                    Unit::Percent,
                    Source::sysfs(kgsl.join("gpu_busy_percentage").display().to_string()),
                ),
            }
        }
        None => Metric::unsupported(
            Unit::Percent,
            Source::sysfs(kgsl.join("gpu_busy_percentage").display().to_string()),
        ),
    };
    t.throttling = Metric::unsupported(Unit::State, Source::sysfs(kgsl.display().to_string()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_adreno() {
        assert_eq!(
            model_from_compatible(&["qcom,adreno-630.2".into()]).as_deref(),
            Some("Qualcomm Adreno 630")
        );
        assert_eq!(
            model_from_compatible(&["qcom,adreno".into()]).as_deref(),
            Some("Qualcomm Adreno")
        );
        assert_eq!(model_from_compatible(&["arm,mali-g710".into()]), None);
    }
}
