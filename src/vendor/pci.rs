//! PCI vendor/device name database.
//!
//! A compact built-in vendor table is always available. The full `pci.ids`
//! database is parsed from the system when installed, providing device names
//! for GPUs, NICs, storage controllers and chipsets without embedding a
//! megabyte of data in the library.

use crate::fs::ReadOnlyRoot;
use std::collections::HashMap;
use std::path::Path;

/// Well-known PCI vendor names.
pub fn vendor_name(id: u16) -> Option<&'static str> {
    Some(match id {
        0x1000 => "Broadcom / LSI",
        0x1002 => "Advanced Micro Devices (AMD)",
        0x1013 => "Cirrus Logic",
        0x1014 => "IBM",
        0x1022 => "Advanced Micro Devices (AMD)",
        0x1028 => "Dell",
        0x1033 => "NEC",
        0x1039 => "Silicon Integrated Systems (SiS)",
        0x103c => "Hewlett-Packard",
        0x1043 => "ASUSTeK",
        0x104a => "STMicroelectronics",
        0x106b => "Apple",
        0x10de => "NVIDIA",
        0x10ec => "Realtek",
        0x1106 => "VIA Technologies",
        0x111d => "Microchip / IDT",
        0x11ab => "Marvell",
        0x1234 => "QEMU",
        0x1344 => "Micron",
        0x13b5 => "ARM",
        0x1414 => "Microsoft",
        0x144d => "Samsung Electronics",
        0x14c3 => "MediaTek",
        0x14e4 => "Broadcom",
        0x15ad => "VMware",
        0x15b3 => "Mellanox",
        0x15b7 => "Sandisk / Western Digital",
        0x168c => "Qualcomm Atheros",
        0x17cb => "Qualcomm",
        0x1814 => "Ralink",
        0x1ae0 => "Google",
        0x1af4 => "Red Hat / Virtio",
        0x1b21 => "ASMedia",
        0x1c5c => "SK Hynix",
        0x1d0f => "Amazon",
        0x1d87 => "Rockchip",
        0x1de1 => "Tekram",
        0x1e0f => "Kioxia",
        0x2646 => "Kingston",
        0x5853 => "Xen",
        0x8086 => "Intel",
        0x80ee => "VirtualBox",
        _ => return None,
    })
}

/// Parsed `pci.ids` database.
#[derive(Debug, Clone, Default)]
pub struct PciNames {
    vendors: HashMap<u16, String>,
    devices: HashMap<(u16, u16), String>,
    subsystems: HashMap<(u16, u16, u16, u16), String>,
}

impl PciNames {
    /// Parse the classic `pci.ids` text format.
    pub fn from_text(text: &str) -> Self {
        let mut db = PciNames::default();
        let mut vendor: Option<u16> = None;
        let mut device: Option<u16> = None;
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('C') {
                // Class section: not needed here.
                vendor = None;
                device = None;
                continue;
            }
            let depth = line.len() - line.trim_start_matches('\t').len();
            let rest = line.trim_start_matches('\t').trim();
            match depth {
                0 => {
                    let mut it = rest.splitn(2, char::is_whitespace);
                    let id = it.next().and_then(|s| u16::from_str_radix(s, 16).ok());
                    let name = it.next().unwrap_or("").trim();
                    vendor = id;
                    device = None;
                    if let Some(id) = id {
                        db.vendors.insert(id, name.to_string());
                    }
                }
                1 => {
                    let mut it = rest.splitn(2, char::is_whitespace);
                    let id = it.next().and_then(|s| u16::from_str_radix(s, 16).ok());
                    let name = it.next().unwrap_or("").trim();
                    device = id;
                    if let (Some(v), Some(d)) = (vendor, id) {
                        db.devices.insert((v, d), name.to_string());
                    }
                }
                2 => {
                    let mut it = rest.splitn(3, char::is_whitespace);
                    let sv = it.next().and_then(|s| u16::from_str_radix(s, 16).ok());
                    let sd = it.next().and_then(|s| u16::from_str_radix(s, 16).ok());
                    let name = it.next().unwrap_or("").trim();
                    if let (Some(v), Some(d), Some(sv), Some(sd)) = (vendor, device, sv, sd) {
                        db.subsystems.insert((v, d, sv, sd), name.to_string());
                    }
                }
                _ => {}
            }
        }
        db
    }

    /// Load `pci.ids` from the usual locations, if present.
    pub fn load(fs: &ReadOnlyRoot) -> Option<Self> {
        const CANDIDATES: [&str; 4] = [
            "/usr/share/misc/pci.ids",
            "/usr/share/hwdata/pci.ids",
            "/usr/hwdata/pci.ids",
            "/var/lib/pciutils/pci.ids",
        ];
        for path in CANDIDATES {
            if let Some(text) = fs.read_string_opt(Path::new(path)) {
                if text.contains("0000") || text.len() > 100 {
                    return Some(Self::from_text(&text));
                }
            }
        }
        None
    }

    /// Number of parsed vendors.
    pub fn vendor_count(&self) -> usize {
        self.vendors.len()
    }

    /// Vendor name from the database.
    pub fn vendor(&self, id: u16) -> Option<&str> {
        self.vendors.get(&id).map(String::as_str)
    }

    /// Device name from the database.
    pub fn device(&self, vendor: u16, device: u16) -> Option<&str> {
        self.devices.get(&(vendor, device)).map(String::as_str)
    }

    /// Subsystem name from the database.
    pub fn subsystem(&self, vendor: u16, device: u16, sv: u16, sd: u16) -> Option<&str> {
        self.subsystems
            .get(&(vendor, device, sv, sd))
            .map(String::as_str)
    }
}

/// Best available vendor name: full database, then built-in table, then
/// the numeric id.
pub fn resolve_vendor_name(id: u16, db: Option<&PciNames>) -> Option<String> {
    db.and_then(|d| d.vendor(id))
        .map(str::to_string)
        .or_else(|| vendor_name(id).map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
# comment
8086  Intel Corporation
\t1533  Ethernet Controller I210
\t\t8086 0001  Subsystem One
10de  NVIDIA Corporation
\t2484  GA104 [GeForce RTX 3070]
C 03  Display controller
\t00  VGA compatible controller
";

    #[test]
    fn parses_pci_ids() {
        let db = PciNames::from_text(SAMPLE);
        assert_eq!(db.vendor(0x8086), Some("Intel Corporation"));
        assert_eq!(db.vendor(0x10de), Some("NVIDIA Corporation"));
        assert_eq!(db.device(0x10de, 0x2484), Some("GA104 [GeForce RTX 3070]"));
        assert_eq!(
            db.subsystem(0x8086, 0x1533, 0x8086, 0x0001),
            Some("Subsystem One")
        );
        assert_eq!(db.vendor_count(), 2);
    }

    #[test]
    fn builtin_vendors() {
        assert_eq!(vendor_name(0x8086), Some("Intel"));
        assert_eq!(vendor_name(0x10de), Some("NVIDIA"));
        assert_eq!(vendor_name(0xffff), None);
    }
}
