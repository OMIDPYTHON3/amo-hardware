//! Hardware identifiers: PCI addresses, PCI/USB IDs and vendor enums.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// A PCI bus address (`domain:bus:device.function`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PciAddress {
    /// PCI domain (usually 0).
    pub domain: u16,
    /// Bus number.
    pub bus: u8,
    /// Device number.
    pub device: u8,
    /// Function number.
    pub function: u8,
}

impl PciAddress {
    /// Parse a sysfs PCI device name such as `0000:01:00.0`.
    pub fn parse(s: &str) -> Option<Self> {
        let (domain, rest) = s.split_once(':')?;
        let (bus, rest) = rest.split_once(':')?;
        let (device, function) = rest.split_once('.')?;
        Some(PciAddress {
            domain: u16::from_str_radix(domain, 16).ok()?,
            bus: u8::from_str_radix(bus, 16).ok()?,
            device: u8::from_str_radix(device, 16).ok()?,
            function: u8::from_str_radix(function, 16).ok()?,
        })
    }

    /// Compact form used by NVML (`00000000:01:00.0` style handled too).
    pub fn bdf(&self) -> String {
        format!(
            "{:04x}:{:02x}:{:02x}.{}",
            self.domain, self.bus, self.device, self.function
        )
    }
}

impl fmt::Display for PciAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.bdf())
    }
}

impl FromStr for PciAddress {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        PciAddress::parse(s).ok_or(())
    }
}

/// A PCI vendor / device / subsystem tuple.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PciId {
    /// Vendor id (e.g. `0x10de`).
    pub vendor: u16,
    /// Device id.
    pub device: u16,
    /// Subsystem vendor id, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subsystem_vendor: Option<u16>,
    /// Subsystem device id, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subsystem_device: Option<u16>,
}

impl PciId {
    /// Human readable vendor:device id string.
    pub fn id_string(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor, self.device)
    }
}

/// A USB vendor / product tuple.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UsbId {
    /// USB vendor id.
    pub vendor: u16,
    /// USB product id.
    pub product: u16,
}

impl UsbId {
    /// Human readable id string.
    pub fn id_string(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor, self.product)
    }
}

/// GPU / SoC vendor classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuVendor {
    /// NVIDIA.
    Nvidia,
    /// AMD.
    Amd,
    /// Intel.
    Intel,
    /// ARM (Mali).
    Arm,
    /// Qualcomm (Adreno).
    Qualcomm,
    /// Broadcom (VideoCore on Raspberry Pi).
    Broadcom,
    /// Apple.
    Apple,
    /// Imagination Technologies (PowerVR).
    Imagination,
    /// Unknown vendor.
    Unknown,
}

impl GpuVendor {
    /// Map a PCI vendor id to a GPU vendor.
    pub fn from_pci(vendor: u16) -> Self {
        match vendor {
            0x10de => GpuVendor::Nvidia,
            0x1002 => GpuVendor::Amd,
            0x8086 => GpuVendor::Intel,
            0x13b5 => GpuVendor::Arm,
            0x17cb => GpuVendor::Qualcomm,
            0x14e4 => GpuVendor::Broadcom,
            0x106b => GpuVendor::Apple,
            0x1013 | 0x104a => GpuVendor::Imagination,
            _ => GpuVendor::Unknown,
        }
    }

    /// Stable lowercase name.
    pub fn as_str(self) -> &'static str {
        match self {
            GpuVendor::Nvidia => "nvidia",
            GpuVendor::Amd => "amd",
            GpuVendor::Intel => "intel",
            GpuVendor::Arm => "arm",
            GpuVendor::Qualcomm => "qualcomm",
            GpuVendor::Broadcom => "broadcom",
            GpuVendor::Apple => "apple",
            GpuVendor::Imagination => "imagination",
            GpuVendor::Unknown => "unknown",
        }
    }

    /// Human readable vendor name.
    pub fn display_name(self) -> &'static str {
        match self {
            GpuVendor::Nvidia => "NVIDIA",
            GpuVendor::Amd => "AMD",
            GpuVendor::Intel => "Intel",
            GpuVendor::Arm => "ARM",
            GpuVendor::Qualcomm => "Qualcomm",
            GpuVendor::Broadcom => "Broadcom",
            GpuVendor::Apple => "Apple",
            GpuVendor::Imagination => "Imagination Technologies",
            GpuVendor::Unknown => "Unknown",
        }
    }
}

/// Storage device class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageKind {
    /// Rotational hard disk.
    Hdd,
    /// Solid state drive.
    Ssd,
    /// NVMe drive.
    Nvme,
    /// USB mass storage.
    Usb,
    /// eMMC / SD card.
    Mmc,
    /// Optical drive.
    Optical,
    /// Virtual / loop / ram device.
    Virtual,
    /// Not classified.
    Unknown,
}

impl StorageKind {
    /// Stable lowercase name.
    pub fn as_str(self) -> &'static str {
        match self {
            StorageKind::Hdd => "hdd",
            StorageKind::Ssd => "ssd",
            StorageKind::Nvme => "nvme",
            StorageKind::Usb => "usb",
            StorageKind::Mmc => "mmc",
            StorageKind::Optical => "optical",
            StorageKind::Virtual => "virtual",
            StorageKind::Unknown => "unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pci_address() {
        let a = PciAddress::parse("0000:03:00.1").unwrap();
        assert_eq!(a.domain, 0);
        assert_eq!(a.bus, 3);
        assert_eq!(a.device, 0);
        assert_eq!(a.function, 1);
        assert_eq!(a.bdf(), "0000:03:00.1");
        assert_eq!(PciAddress::parse("nope"), None);
    }

    #[test]
    fn gpu_vendor_mapping() {
        assert_eq!(GpuVendor::from_pci(0x10de), GpuVendor::Nvidia);
        assert_eq!(GpuVendor::from_pci(0x1002), GpuVendor::Amd);
        assert_eq!(GpuVendor::from_pci(0x8086), GpuVendor::Intel);
        assert_eq!(GpuVendor::from_pci(0x1234), GpuVendor::Unknown);
    }
}
