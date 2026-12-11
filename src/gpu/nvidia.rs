//! NVIDIA GPU backend via NVML (`libnvidia-ml.so`, loaded at runtime).
//!
//! NVML is the official read-only management interface: it exposes memory,
//! utilization, clocks, temperatures, power, fans, PCIe link state and
//! throttling reasons without touching the driver configuration.

use crate::collectors::Ctx;
#[cfg(feature = "nvidia")]
use crate::models::gpu::PcieInfo;
use crate::models::gpu::{GpuDevice, GpuTelemetry};
#[cfg(feature = "nvidia")]
use crate::models::ids::{GpuVendor, PciAddress, PciId};
use crate::models::metric::Metric;
#[cfg(feature = "nvidia")]
use crate::models::metric::{Availability, Source, Unit};

/// True when the crate was built with the NVML backend.
pub fn compiled() -> bool {
    cfg!(feature = "nvidia")
}

/// Discover NVIDIA GPUs through NVML.
#[cfg(feature = "nvidia")]
pub fn discover(_ctx: &Ctx) -> Vec<GpuDevice> {
    use nvml_wrapper::Nvml;
    let Ok(nvml) = Nvml::init() else {
        return Vec::new();
    };
    let Ok(count) = nvml.device_count() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for index in 0..count {
        let Ok(device) = nvml.device_by_index(index) else {
            continue;
        };
        let pci = device.pci_info().ok();
        let pci_address = pci
            .as_ref()
            .and_then(|p| PciAddress::parse(&p.bus_id))
            .map(|a| a.bdf());
        let pci_id = pci.as_ref().map(|p| PciId {
            vendor: (p.pci_device_id & 0xFFFF) as u16,
            device: (p.pci_device_id >> 16) as u16,
            subsystem_vendor: p.pci_sub_system_id.map(|s| (s & 0xFFFF) as u16),
            subsystem_device: p.pci_sub_system_id.map(|s| (s >> 16) as u16),
        });
        let source = Source::nvml("device");
        let memory = device.memory_info().ok();
        let vram_total = memory
            .as_ref()
            .map(|m| Metric::supported(m.total, Unit::Bytes, source.clone()))
            .unwrap_or_else(|| Metric::unsupported(Unit::Bytes, source.clone()));
        let vram_used = memory
            .as_ref()
            .map(|m| Metric::supported(m.used, Unit::Bytes, source.clone()))
            .unwrap_or_else(|| Metric::unsupported(Unit::Bytes, source.clone()));
        let vram_free = memory
            .as_ref()
            .map(|m| Metric::supported(m.free, Unit::Bytes, source.clone()))
            .unwrap_or_else(|| Metric::unsupported(Unit::Bytes, source.clone()));
        let pcie = PcieInfo {
            generation: device
                .current_pcie_link_gen()
                .map(|v| {
                    Metric::supported(v as u64, Unit::Count, Source::nvml("current_pcie_link_gen"))
                })
                .unwrap_or_else(|_| {
                    Metric::unsupported(Unit::Count, Source::nvml("current_pcie_link_gen"))
                }),
            width: device
                .current_pcie_link_width()
                .map(|v| {
                    Metric::supported(
                        v as u64,
                        Unit::Count,
                        Source::nvml("current_pcie_link_width"),
                    )
                })
                .unwrap_or_else(|_| {
                    Metric::unsupported(Unit::Count, Source::nvml("current_pcie_link_width"))
                }),
            max_generation: device
                .max_pcie_link_gen()
                .map(|v| {
                    Metric::supported(v as u64, Unit::Count, Source::nvml("max_pcie_link_gen"))
                })
                .unwrap_or_else(|_| {
                    Metric::unsupported(Unit::Count, Source::nvml("max_pcie_link_gen"))
                }),
            max_width: device
                .max_pcie_link_width()
                .map(|v| {
                    Metric::supported(v as u64, Unit::Count, Source::nvml("max_pcie_link_width"))
                })
                .unwrap_or_else(|_| {
                    Metric::unsupported(Unit::Count, Source::nvml("max_pcie_link_width"))
                }),
            address: pci_address.clone(),
        };
        let mut capabilities = vec!["memory".to_string(), "pci".to_string()];
        if device.utilization_rates().is_ok() {
            capabilities.push("utilization".into());
        }
        out.push(GpuDevice {
            id: pci_address
                .clone()
                .map(|a| format!("pci:{a}"))
                .unwrap_or_else(|| format!("nvml:{index}")),
            vendor: GpuVendor::Nvidia,
            vendor_name: Some("NVIDIA".into()),
            model: device.name().ok(),
            architecture: device.architecture().ok().map(|a| a.to_string()),
            pci_id,
            pci_address,
            driver: Some("nvidia".into()),
            driver_version: nvml.sys_driver_version().ok(),
            vbios_version: device.vbios_version().ok(),
            backends: vec!["nvml".into()],
            sysfs_path: None,
            backend_index: Some(index),
            integrated: None,
            vram_total,
            vram_used,
            vram_free,
            gtt_total: Metric::unsupported(Unit::Bytes, source),
            pcie: Some(pcie),
            capabilities,
            availability: Availability::Supported,
        });
    }
    out
}

/// Stub when the NVML feature is disabled.
#[cfg(not(feature = "nvidia"))]
pub fn discover(_ctx: &Ctx) -> Vec<GpuDevice> {
    Vec::new()
}

/// Fill NVIDIA telemetry for one device.
pub fn telemetry(ctx: &Ctx, device: &GpuDevice, t: &mut GpuTelemetry) {
    let _ = (ctx, device);
    #[cfg(feature = "nvidia")]
    {
        use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
        use nvml_wrapper::Nvml;
        let Ok(nvml) = Nvml::init() else {
            mark_unavailable(t, "NVML unavailable");
            return;
        };
        let nv = match device.pci_address.as_deref().and_then(|addr| {
            let nvml_addr = format!("0000{addr}");
            nvml.device_by_pci_bus_id(nvml_addr).ok()
        }) {
            Some(d) => d,
            None => match device
                .backend_index
                .and_then(|i| nvml.device_by_index(i).ok())
            {
                Some(d) => d,
                None => {
                    mark_unavailable(t, "NVML device not found");
                    return;
                }
            },
        };

        if let Ok(u) = nv.utilization_rates() {
            t.utilization =
                Metric::supported(u.gpu as f64, Unit::Percent, Source::nvml("utilization.gpu"));
            t.memory_utilization = Metric::supported(
                u.memory as f64,
                Unit::Percent,
                Source::nvml("utilization.memory"),
            );
        }
        if let Ok(m) = nv.memory_info() {
            t.vram_total = Metric::supported(m.total, Unit::Bytes, Source::nvml("memory.total"));
            t.vram_used = Metric::supported(m.used, Unit::Bytes, Source::nvml("memory.used"));
            t.vram_free = Metric::supported(m.free, Unit::Bytes, Source::nvml("memory.free"));
        }
        if let Ok(c) = nv.clock_info(Clock::Graphics) {
            t.core_clock =
                Metric::supported(c as u64, Unit::Megahertz, Source::nvml("clock.graphics"));
        }
        if let Ok(c) = nv.clock_info(Clock::Memory) {
            t.memory_clock =
                Metric::supported(c as u64, Unit::Megahertz, Source::nvml("clock.memory"));
        }
        if let Ok(temp) = nv.temperature(TemperatureSensor::Gpu) {
            t.temperature =
                Metric::supported(temp as f64, Unit::Celsius, Source::nvml("temperature.gpu"));
        }
        if let Ok(p) = nv.power_usage() {
            t.power = Metric::supported(p as f64 / 1000.0, Unit::Watts, Source::nvml("power.draw"));
        }
        if let Ok(limit) = nv.power_management_limit() {
            t.power_limit = Metric::supported(
                limit as f64 / 1000.0,
                Unit::Watts,
                Source::nvml("power.limit"),
            );
        }
        if let Ok(fan) = nv.fan_speed(0) {
            t.fan_percent = Metric::supported(fan as f64, Unit::Percent, Source::nvml("fan.speed"));
        }
        if let Ok(rpm) = nv.fan_speed_rpm(0) {
            t.fan_rpm = Metric::supported(rpm as u64, Unit::Rpm, Source::nvml("fan.rpm"));
        }
        if let Ok(state) = nv.performance_state() {
            t.performance_state = Metric::supported(
                format!("{state:?}"),
                Unit::State,
                Source::nvml("performance_state"),
            );
        }
        if let Ok(reasons) = nv.current_throttle_reasons() {
            let names: Vec<&str> = reasons.iter_names().map(|(name, _)| name).collect();
            let text = if names.is_empty() {
                "none".to_string()
            } else {
                names.join(",")
            };
            t.throttling = Metric::supported(text, Unit::State, Source::nvml("throttle_reasons"));
        } else {
            t.throttling = Metric::unsupported(Unit::State, Source::nvml("throttle_reasons"));
        }
    }
    #[cfg(not(feature = "nvidia"))]
    {
        let _ = ctx;
        mark_unavailable(t, "built without the nvidia feature");
    }
}

fn mark_unavailable(t: &mut GpuTelemetry, _reason: &str) {
    // Leave existing metrics untouched; only fill missing ones with an
    // explicit unavailability marker.
    {
        let m = &mut t.utilization;
        if m.value.is_none() {
            *m = Metric::unavailable(m.unit, m.source.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_compiles() {
        assert_eq!(compiled(), cfg!(feature = "nvidia"));
    }
}
