//! GPU inventory and telemetry models shared by every vendor backend.

use crate::models::ids::{GpuVendor, PciId};
use crate::models::metric::{Availability, Metric, Source};
use serde::{Deserialize, Serialize};

/// PCIe link information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PcieInfo {
    /// Current link generation.
    pub generation: Metric<u64>,
    /// Current link width (lanes).
    pub width: Metric<u64>,
    /// Maximum generation.
    pub max_generation: Metric<u64>,
    /// Maximum width.
    pub max_width: Metric<u64>,
    /// PCI address.
    pub address: Option<String>,
}

/// Static GPU information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuDevice {
    /// Stable identifier (`pci:0000:01:00.0`, `nvml:0`, `dt:gpu`).
    pub id: String,
    /// Vendor.
    pub vendor: GpuVendor,
    /// Vendor display name.
    pub vendor_name: Option<String>,
    /// Model / marketing name.
    pub model: Option<String>,
    /// Architecture / codename where known.
    pub architecture: Option<String>,
    /// PCI ids when the GPU is on a PCI bus.
    pub pci_id: Option<PciId>,
    /// PCI address.
    pub pci_address: Option<String>,
    /// Kernel driver.
    pub driver: Option<String>,
    /// Driver version.
    pub driver_version: Option<String>,
    /// VBIOS version.
    pub vbios_version: Option<String>,
    /// Backends that contributed to this device.
    pub backends: Vec<String>,
    /// sysfs directory of the device, when it has one.
    pub sysfs_path: Option<String>,
    /// Index inside the primary backend (NVML index, DRM card number).
    pub backend_index: Option<u32>,
    /// Integrated GPU (shares system memory).
    pub integrated: Option<bool>,
    /// Total VRAM.
    pub vram_total: Metric<u64>,
    /// Used VRAM.
    pub vram_used: Metric<u64>,
    /// Free VRAM.
    pub vram_free: Metric<u64>,
    /// GTT / shared memory total (AMD APUs).
    pub gtt_total: Metric<u64>,
    /// PCIe link info.
    pub pcie: Option<PcieInfo>,
    /// Capabilities reported by the backend.
    pub capabilities: Vec<String>,
    /// Availability of the device.
    pub availability: Availability,
}

/// Live GPU telemetry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuTelemetry {
    /// Device id matching [`GpuDevice::id`].
    pub id: String,
    /// Vendor.
    pub vendor: GpuVendor,
    /// Model.
    pub model: Option<String>,
    /// GPU utilization.
    pub utilization: Metric<f64>,
    /// Memory controller utilization.
    pub memory_utilization: Metric<f64>,
    /// Total VRAM.
    pub vram_total: Metric<u64>,
    /// Used VRAM.
    pub vram_used: Metric<u64>,
    /// Free VRAM.
    pub vram_free: Metric<u64>,
    /// Graphics/core clock.
    pub core_clock: Metric<u64>,
    /// Memory clock.
    pub memory_clock: Metric<u64>,
    /// Temperature.
    pub temperature: Metric<f64>,
    /// Board power draw.
    pub power: Metric<f64>,
    /// Power limit.
    pub power_limit: Metric<f64>,
    /// Fan speed in RPM.
    pub fan_rpm: Metric<u64>,
    /// Fan speed in percent.
    pub fan_percent: Metric<f64>,
    /// Performance state (P-state, DPM level).
    pub performance_state: Metric<String>,
    /// Active throttling reasons.
    pub throttling: Metric<String>,
    /// PCIe link state.
    pub pcie: Option<PcieInfo>,
}

impl GpuTelemetry {
    /// Empty telemetry skeleton for a device, with every metric unsupported.
    pub fn for_device(device: &GpuDevice) -> Self {
        let src = Source::derived("gpu backend");
        GpuTelemetry {
            id: device.id.clone(),
            vendor: device.vendor,
            model: device.model.clone(),
            utilization: Metric::unsupported(crate::models::metric::Unit::Percent, src.clone()),
            memory_utilization: Metric::unsupported(
                crate::models::metric::Unit::Percent,
                src.clone(),
            ),
            vram_total: device.vram_total.clone(),
            vram_used: Metric::unsupported(crate::models::metric::Unit::Bytes, src.clone()),
            vram_free: Metric::unsupported(crate::models::metric::Unit::Bytes, src.clone()),
            core_clock: Metric::unsupported(crate::models::metric::Unit::Megahertz, src.clone()),
            memory_clock: Metric::unsupported(crate::models::metric::Unit::Megahertz, src.clone()),
            temperature: Metric::unsupported(crate::models::metric::Unit::Celsius, src.clone()),
            power: Metric::unsupported(crate::models::metric::Unit::Watts, src.clone()),
            power_limit: Metric::unsupported(crate::models::metric::Unit::Watts, src.clone()),
            fan_rpm: Metric::unsupported(crate::models::metric::Unit::Rpm, src.clone()),
            fan_percent: Metric::unsupported(crate::models::metric::Unit::Percent, src.clone()),
            performance_state: Metric::unsupported(crate::models::metric::Unit::State, src.clone()),
            throttling: Metric::unsupported(crate::models::metric::Unit::State, src),
            pcie: None,
        }
    }
}
