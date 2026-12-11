//! Generic DRM (Direct Rendering Manager) discovery.
//!
//! Every GPU driver exposes a `/sys/class/drm/cardN` node with a `device`
//! symlink. This module gives the vendor backends a uniform view of the card
//! (PCI ids, driver, device-tree node, render node, hwmon) without assuming a
//! particular vendor.

use crate::fs::ReadOnlyRoot;
use crate::models::ids::{GpuVendor, PciAddress, PciId};
use crate::models::metric::{Metric, Source, Unit};
use crate::util::parsers::parse_hex;
use std::path::{Path, PathBuf};

/// One DRM card.
#[derive(Debug, Clone, PartialEq)]
pub struct DrmCard {
    /// `cardN` name.
    pub name: String,
    /// `/sys/class/drm/cardN`.
    pub path: PathBuf,
    /// Resolved `/sys/class/drm/cardN/device` directory.
    pub device_path: PathBuf,
    /// PCI address, when the GPU is a PCI device.
    pub pci_address: Option<PciAddress>,
    /// PCI ids, when available.
    pub pci_id: Option<PciId>,
    /// Kernel driver (`amdgpu`, `i915`, `xe`, `nouveau`, `panfrost`, `msm`, `v3d`).
    pub driver: Option<String>,
    /// GPU vendor classification.
    pub vendor: GpuVendor,
    /// Device class code.
    pub class_code: Option<u32>,
    /// Render node name (`renderD128`).
    pub render_node: Option<String>,
    /// Minor number of the render node.
    pub render_minor: Option<u32>,
    /// Device-tree node path for platform GPUs.
    pub of_node: Option<PathBuf>,
    /// Device-tree compatible strings.
    pub compatible: Vec<String>,
    /// Model string from device tree or sysfs, when present.
    pub model: Option<String>,
}

impl DrmCard {
    /// Stable device id (`pci:0000:01:00.0`, `dt:...`, `drm:card0`).
    pub fn id(&self) -> String {
        if let Some(addr) = self.pci_address {
            format!("pci:{addr}")
        } else if let Some(node) = &self.of_node {
            format!("dt:{}", node.display())
        } else {
            format!("drm:{}", self.name)
        }
    }

    /// Directory holding the driver's hwmon entries, when present.
    pub fn hwmon_dirs(&self, fs: &ReadOnlyRoot) -> Vec<PathBuf> {
        fs.read_dir_opt(&self.device_path.join("hwmon"))
    }

    /// PCIe link information from sysfs.
    pub fn pcie_info(&self, fs: &ReadOnlyRoot) -> Option<crate::models::gpu::PcieInfo> {
        let dev = &self.device_path;
        let speed = |file: &str| -> Metric<u64> {
            match fs.read_trimmed(&dev.join(file)) {
                Some(text) => {
                    // "8.0 GT/s PCIe" -> generation 3, "16.0 GT/s PCIe" -> 4, "32.0 GT/s" -> 5
                    let gts: Option<f64> =
                        text.split_whitespace().next().and_then(|v| v.parse().ok());
                    let gens = match gts {
                        Some(v) if v >= 60.0 => Some(6),
                        Some(v) if v >= 30.0 => Some(5),
                        Some(v) if v >= 15.0 => Some(4),
                        Some(v) if v >= 7.0 => Some(3),
                        Some(v) if v >= 4.0 => Some(2),
                        Some(v) if v > 0.0 => Some(1),
                        _ => None,
                    };
                    match gens {
                        Some(g) => Metric::supported(
                            g,
                            Unit::Count,
                            Source::sysfs(dev.join(file).display().to_string()),
                        ),
                        None => Metric::error(
                            "unparsable PCIe speed",
                            Unit::Count,
                            Source::sysfs(dev.join(file).display().to_string()),
                        ),
                    }
                }
                None => Metric::unsupported(
                    Unit::Count,
                    Source::sysfs(dev.join(file).display().to_string()),
                ),
            }
        };
        let width = |file: &str| -> Metric<u64> {
            match fs
                .read_trimmed(&dev.join(file))
                .and_then(|t| t.trim_start_matches('x').parse::<u64>().ok())
            {
                Some(w) => Metric::supported(
                    w,
                    Unit::Count,
                    Source::sysfs(dev.join(file).display().to_string()),
                ),
                None => Metric::unsupported(
                    Unit::Count,
                    Source::sysfs(dev.join(file).display().to_string()),
                ),
            }
        };
        let generation = speed("current_link_speed");
        let width_cur = width("current_link_width");
        if generation.value.is_none() && width_cur.value.is_none() {
            return None;
        }
        Some(crate::models::gpu::PcieInfo {
            generation,
            width: width_cur,
            max_generation: speed("max_link_speed"),
            max_width: width("max_link_width"),
            address: self.pci_address.map(|a| a.bdf()),
        })
    }
}

/// Discover all DRM cards.
pub fn cards(fs: &ReadOnlyRoot) -> Vec<DrmCard> {
    let mut out = Vec::new();
    let drm_dir = fs.sys_path("class/drm");
    let entries = fs.read_dir_opt(&drm_dir);
    for dir in &entries {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_card(name) {
            continue;
        }
        let device_path = match fs.resolve_link(&dir.join("device")) {
            Some(p) => p,
            None => continue,
        };
        let pci_address = pci_address_from_path(&device_path);
        let pci_id = pci_address.and_then(|_| pci_id_at(fs, &device_path));
        let driver = fs.driver_name(dir).or_else(|| fs.driver_name(&device_path));
        let of_node = fs.resolve_link(&device_path.join("of_node"));
        let compatible = of_node
            .as_deref()
            .and_then(|node| fs.read_bytes_opt(&node.join("compatible")))
            .map(|bytes| crate::util::parsers::nul_strings(&bytes))
            .unwrap_or_default();
        let vendor = vendor_of(fs, &device_path, &compatible);
        let render = entries.iter().find_map(|entry| {
            let n = entry.file_name()?.to_str()?;
            if !n.starts_with("renderD") {
                return None;
            }
            let dev = fs.resolve_link(&entry.join("device"))?;
            (dev == device_path).then(|| n.to_string())
        });
        let render_minor = render
            .as_deref()
            .and_then(|r| r.strip_prefix("renderD"))
            .and_then(|n| n.parse::<u32>().ok());
        let model = fs
            .read_trimmed(&device_path.join("product_name"))
            .or_else(|| {
                of_node
                    .as_deref()
                    .and_then(|node| fs.read_bytes_opt(&node.join("model")))
                    .map(|b| String::from_utf8_lossy(&b).trim_matches('\0').to_string())
            })
            .filter(|m| !m.is_empty());
        out.push(DrmCard {
            name: name.to_string(),
            path: dir.clone(),
            device_path,
            pci_address,
            pci_id,
            driver,
            vendor,
            class_code: fs
                .read_trimmed(&dir.join("device/class"))
                .and_then(|c| parse_hex(&c))
                .map(|v| v as u32),
            render_node: render,
            render_minor,
            of_node,
            compatible,
            model,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// True for `cardN` (not connectors, not render nodes).
pub fn is_card(name: &str) -> bool {
    name.strip_prefix("card")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

fn pci_address_from_path(path: &Path) -> Option<PciAddress> {
    path.components()
        .rev()
        .filter_map(|c| c.as_os_str().to_str())
        .find_map(PciAddress::parse)
}

fn pci_id_at(fs: &ReadOnlyRoot, device: &Path) -> Option<PciId> {
    let hex = |name: &str| {
        fs.read_trimmed(&device.join(name))
            .and_then(|v| parse_hex(&v))
    };
    Some(PciId {
        vendor: hex("vendor")? as u16,
        device: hex("device")? as u16,
        subsystem_vendor: hex("subsystem_vendor").map(|v| v as u16),
        subsystem_device: hex("subsystem_device").map(|v| v as u16),
    })
}

fn vendor_of(fs: &ReadOnlyRoot, device: &Path, compatible: &[String]) -> GpuVendor {
    if let Some(vendor) = fs
        .read_trimmed(&device.join("vendor"))
        .and_then(|v| parse_hex(&v))
    {
        let gpu = GpuVendor::from_pci(vendor as u16);
        if gpu != GpuVendor::Unknown {
            return gpu;
        }
    }
    for c in compatible {
        let c = c.to_ascii_lowercase();
        if c.contains("adreno") || c.contains("qcom") || c.contains("kgsl") {
            return GpuVendor::Qualcomm;
        }
        if c.contains("mali") || c.contains("arm,") || c.contains("panfrost") {
            return GpuVendor::Arm;
        }
        if c.contains("v3d") || c.contains("brcm") || c.contains("raspberrypi") {
            return GpuVendor::Broadcom;
        }
        if c.contains("apple") {
            return GpuVendor::Apple;
        }
        if c.contains("imagination") || c.contains("powervr") {
            return GpuVendor::Imagination;
        }
    }
    GpuVendor::Unknown
}

/// Clock from a `pp_dpm_*` file: the line marked with `*` is active.
pub fn active_dpm_clock_mhz(fs: &ReadOnlyRoot, path: &Path) -> Option<u64> {
    let text = fs.read_string_opt(path)?;
    for line in text.lines() {
        if !line.contains('*') {
            continue;
        }
        // "0: 500Mhz *"
        let value = line.split(':').nth(1)?.trim();
        let number: String = value
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        return number.parse::<f64>().ok().map(|v| v.round() as u64);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::AccessPolicy;
    use crate::fs::FsRoots;

    #[test]
    fn card_names() {
        assert!(is_card("card0"));
        assert!(is_card("card12"));
        assert!(!is_card("card0-HDMI-A-1"));
        assert!(!is_card("renderD128"));
        assert!(!is_card("cardX"));
    }

    #[test]
    fn parses_pci_address_from_device_path() {
        let p = Path::new("/sys/devices/pci0000:00/0000:00:01.0/0000:01:00.0");
        assert_eq!(
            pci_address_from_path(p).map(|a| a.bdf()),
            Some("0000:01:00.0".to_string())
        );
        assert_eq!(
            pci_address_from_path(Path::new("/sys/devices/platform/soc/gpu")),
            None
        );
    }

    #[test]
    fn discovers_mock_card() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let dev = base.join("sys/devices/pci0000:00/0000:01:00.0");
        std::fs::create_dir_all(dev.join("drm/card0")).unwrap();
        std::fs::create_dir_all(base.join("sys/class/drm/card0")).unwrap();
        std::fs::create_dir_all(base.join("sys/class/drm/renderD128")).unwrap();
        std::os::unix::fs::symlink(&dev, base.join("sys/class/drm/card0/device")).unwrap();
        std::os::unix::fs::symlink(&dev, base.join("sys/class/drm/renderD128/device")).unwrap();
        std::fs::write(dev.join("vendor"), "0x1002\n").unwrap();
        std::fs::write(dev.join("device"), "0x73bf\n").unwrap();
        std::fs::write(dev.join("class"), "0x030000\n").unwrap();
        std::os::unix::fs::symlink("/sys/bus/pci/drivers/amdgpu", dev.join("driver")).unwrap();

        let fs = ReadOnlyRoot::with_roots(FsRoots::under(base), AccessPolicy::elevated_read_only());
        let cards = cards(&fs);
        assert_eq!(cards.len(), 1);
        let card = &cards[0];
        assert_eq!(card.name, "card0");
        assert_eq!(card.vendor, GpuVendor::Amd);
        assert_eq!(card.driver.as_deref(), Some("amdgpu"));
        assert_eq!(card.render_node.as_deref(), Some("renderD128"));
        assert_eq!(card.render_minor, Some(128));
        assert_eq!(card.id(), "pci:0000:01:00.0");
    }
}
