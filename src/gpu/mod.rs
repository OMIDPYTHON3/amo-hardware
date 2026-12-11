//! GPU subsystem: DRM discovery plus per-vendor backends.
//!
//! Backends are independent but cooperate on one device record per physical
//! GPU: DRM provides the card and PCI identity, NVML/amdgpu/i915/KGSL/devfreq
//! provide vendor telemetry. Unsupported metrics stay explicitly unsupported.

pub mod adreno;
pub mod amd;
pub mod drm;
pub mod intel;
pub mod mali;
pub mod nvidia;

use crate::capabilities::GpuVendorCapability;
use crate::collectors::Ctx;
use crate::models::gpu::{GpuDevice, GpuTelemetry};
use crate::models::ids::GpuVendor;
use crate::models::metric::{Availability, Metric, Source, Unit};
use crate::models::system::InterfaceStatus;
use std::path::Path;

/// Result of GPU discovery.
#[derive(Debug, Clone, Default)]
pub struct GpuDiscovery {
    /// Discovered GPUs.
    pub devices: Vec<GpuDevice>,
    /// Per-vendor backend capabilities.
    pub vendor_capabilities: Vec<GpuVendorCapability>,
}

/// Discover all GPUs using every available backend.
pub fn discover(ctx: &Ctx) -> GpuDiscovery {
    let cards = drm::cards(ctx.fs);
    let mut nvidia_devices = nvidia::discover(ctx);
    let mut devices = Vec::new();

    for card in &cards {
        let mut device = base_device(ctx, card);
        match card.vendor {
            GpuVendor::Amd => amd::enrich(ctx, card, &mut device),
            GpuVendor::Intel => intel::enrich(ctx, card, &mut device),
            GpuVendor::Arm => mali::enrich(ctx, card, &mut device),
            GpuVendor::Qualcomm => adreno::enrich(ctx, card, &mut device),
            GpuVendor::Broadcom => enrich_broadcom(ctx, card, &mut device),
            GpuVendor::Nvidia => {
                if let Some(pos) = nvidia_devices
                    .iter()
                    .position(|nv| nv.pci_address.is_some() && nv.pci_address == device.pci_address)
                {
                    let nv = nvidia_devices.remove(pos);
                    merge_nvml(&mut device, nv);
                }
            }
            _ => {}
        }
        device.backends.sort();
        device.backends.dedup();
        devices.push(device);
    }
    devices.extend(nvidia_devices);

    let vendor_capabilities = vendor_capabilities(&devices);
    GpuDiscovery {
        devices,
        vendor_capabilities,
    }
}

fn base_device(ctx: &Ctx, card: &drm::DrmCard) -> GpuDevice {
    let source = Source::drm(card.path.display().to_string());
    let vendor_name = card.vendor.display_name().to_string();
    let model = card
        .model
        .clone()
        .or_else(|| {
            card.pci_id.and_then(|id| {
                ctx.pci_names
                    .and_then(|db| db.device(id.vendor, id.device).map(str::to_string))
            })
        })
        .or_else(|| {
            card.compatible
                .iter()
                .find(|c| {
                    c.contains("gpu")
                        || c.contains("v3d")
                        || c.contains("mali")
                        || c.contains("adreno")
                })
                .cloned()
        });
    GpuDevice {
        id: card.id(),
        vendor: card.vendor,
        vendor_name: Some(vendor_name),
        model,
        architecture: None,
        pci_id: card.pci_id,
        pci_address: card.pci_address.map(|a| a.bdf()),
        driver: card.driver.clone(),
        driver_version: None,
        vbios_version: None,
        backends: vec!["drm".into()],
        sysfs_path: Some(card.path.display().to_string()),
        backend_index: card
            .name
            .strip_prefix("card")
            .and_then(|n| n.parse::<u32>().ok()),
        integrated: None,
        vram_total: Metric::unsupported(Unit::Bytes, source.clone()),
        vram_used: Metric::unsupported(Unit::Bytes, source.clone()),
        vram_free: Metric::unsupported(Unit::Bytes, source.clone()),
        gtt_total: Metric::unsupported(Unit::Bytes, source.clone()),
        pcie: card.pcie_info(ctx.fs),
        capabilities: Vec::new(),
        availability: Availability::Supported,
    }
}

fn enrich_broadcom(ctx: &Ctx, card: &drm::DrmCard, device: &mut GpuDevice) {
    let combined = card.compatible.join(" ");
    if combined.contains("2712") {
        device.model = Some("Broadcom VideoCore VII".into());
        device.architecture = Some("V3D (VideoCore VII)".into());
    } else if combined.contains("2711") || combined.contains("283") || combined.contains("v3d") {
        device.model = Some("Broadcom VideoCore VI".into());
        device.architecture = Some("V3D (VideoCore VI)".into());
    }
    device.integrated = Some(true);
    device.backends.push("v3d".into());
    device.driver_version = ctx.fs.read_trimmed(&ctx.fs.sys_path("module/v3d/version"));
}

fn merge_nvml(base: &mut GpuDevice, nv: GpuDevice) {
    base.backends.extend(nv.backends);
    if base.backend_index.is_none() {
        base.backend_index = nv.backend_index;
    }
    if base.model.is_none() {
        base.model = nv.model;
    }
    if base.architecture.is_none() {
        base.architecture = nv.architecture;
    }
    if base.driver_version.is_none() {
        base.driver_version = nv.driver_version;
    }
    if base.vbios_version.is_none() {
        base.vbios_version = nv.vbios_version;
    }
    if base.pcie.is_none() {
        base.pcie = nv.pcie;
    }
    for (dst, src) in [
        (&mut base.vram_total, nv.vram_total),
        (&mut base.vram_used, nv.vram_used),
        (&mut base.vram_free, nv.vram_free),
    ] {
        if src.value.is_some() {
            *dst = src;
        }
    }
    base.capabilities.extend(nv.capabilities);
    base.capabilities.sort();
    base.capabilities.dedup();
}

fn vendor_capabilities(devices: &[GpuDevice]) -> Vec<GpuVendorCapability> {
    let vendors = [
        (GpuVendor::Nvidia, vec!["nvml", "drm", "nouveau", "hwmon"]),
        (GpuVendor::Amd, vec!["amdgpu-sysfs", "kfd", "hwmon", "drm"]),
        (
            GpuVendor::Intel,
            vec!["i915-sysfs", "xe-sysfs", "hwmon", "drm"],
        ),
        (
            GpuVendor::Arm,
            vec!["devicetree", "devfreq", "panfrost/kbase"],
        ),
        (GpuVendor::Qualcomm, vec!["kgsl", "devfreq", "devicetree"]),
        (GpuVendor::Broadcom, vec!["v3d", "devicetree", "hwmon"]),
    ];
    vendors
        .into_iter()
        .map(|(vendor, backends)| {
            let present = devices.iter().any(|d| d.vendor == vendor);
            let status = if present {
                InterfaceStatus::Available
            } else {
                InterfaceStatus::Absent
            };
            let mut backends: Vec<String> = backends.into_iter().map(str::to_string).collect();
            if vendor == GpuVendor::Nvidia && !nvidia::compiled() {
                backends.retain(|b| b != "nvml");
            }
            GpuVendorCapability {
                vendor: vendor.as_str().to_string(),
                backends,
                status,
            }
        })
        .collect()
}

/// Collect telemetry for previously discovered GPUs.
pub fn collect_telemetry(ctx: &Ctx, devices: &[GpuDevice]) -> Vec<GpuTelemetry> {
    devices
        .iter()
        .map(|device| {
            let mut t = GpuTelemetry::for_device(device);
            fill_common_hwmon(ctx, device, &mut t);
            match device.vendor {
                GpuVendor::Nvidia => nvidia::telemetry(ctx, device, &mut t),
                GpuVendor::Amd => amd::telemetry(ctx, device, &mut t),
                GpuVendor::Intel => intel::telemetry(ctx, device, &mut t),
                GpuVendor::Arm => mali::telemetry(ctx, device, &mut t),
                GpuVendor::Qualcomm => adreno::telemetry(ctx, device, &mut t),
                _ => {}
            }
            t
        })
        .collect()
}

fn fill_common_hwmon(ctx: &Ctx, device: &GpuDevice, t: &mut GpuTelemetry) {
    let Some(card_dir) = device.sysfs_path.as_deref().map(Path::new) else {
        return;
    };
    let dev = card_dir.join("device");
    for hwmon in ctx.fs.read_dir_opt(&dev.join("hwmon")) {
        if t.temperature.value.is_none() {
            if let Some(raw) = ctx.fs.read_f64(&hwmon.join("temp1_input")) {
                t.temperature = Metric::supported(
                    raw / 1000.0,
                    Unit::Celsius,
                    Source::sysfs(hwmon.join("temp1_input").display().to_string()),
                );
            }
        }
        if t.power.value.is_none() {
            if let Some(raw) = ctx
                .fs
                .read_f64(&hwmon.join("power1_average"))
                .or_else(|| ctx.fs.read_f64(&hwmon.join("power1_input")))
            {
                t.power = Metric::supported(
                    raw / 1_000_000.0,
                    Unit::Watts,
                    Source::sysfs(hwmon.join("power1_average").display().to_string()),
                );
            }
        }
        if t.fan_rpm.value.is_none() {
            if let Some(raw) = ctx.fs.read_f64(&hwmon.join("fan1_input")) {
                t.fan_rpm = Metric::supported(
                    raw.round() as u64,
                    Unit::Rpm,
                    Source::sysfs(hwmon.join("fan1_input").display().to_string()),
                );
            }
        }
        if t.power_limit.value.is_none() {
            if let Some(raw) = ctx.fs.read_f64(&hwmon.join("power1_cap")) {
                t.power_limit = Metric::supported(
                    raw / 1_000_000.0,
                    Unit::Watts,
                    Source::sysfs(hwmon.join("power1_cap").display().to_string()),
                );
            }
        }
    }
}
