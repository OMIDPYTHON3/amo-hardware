//! USB vendor/product name database (built-in vendors + optional `usb.ids`).

use crate::fs::ReadOnlyRoot;
use std::collections::HashMap;
use std::path::Path;

/// Well-known USB vendor names.
pub fn vendor_name(id: u16) -> Option<&'static str> {
    Some(match id {
        0x0424 => "Microchip / SMSC",
        0x045e => "Microsoft",
        0x046d => "Logitech",
        0x0489 => "Foxconn",
        0x04e8 => "Samsung",
        0x04f2 => "Chicony",
        0x04f3 => "Elan",
        0x05ac => "Apple",
        0x0781 => "SanDisk",
        0x0b05 => "ASUSTek",
        0x0bda => "Realtek",
        0x0cf3 => "Qualcomm Atheros",
        0x0e8d => "MediaTek",
        0x1050 => "Yubico",
        0x1058 => "Western Digital",
        0x10c4 => "Silicon Labs",
        0x13d3 => "IMC Networks",
        0x152d => "JMicron",
        0x174c => "ASMedia",
        0x18d1 => "Google",
        0x1b1c => "Corsair",
        0x1d6b => "Linux Foundation",
        0x2109 => "VIA Labs",
        0x2717 => "Xiaomi",
        0x2e8a => "Raspberry Pi",
        0x8087 => "Intel",
        _ => return None,
    })
}

/// Parsed `usb.ids` database.
#[derive(Debug, Clone, Default)]
pub struct UsbNames {
    vendors: HashMap<u16, String>,
    products: HashMap<(u16, u16), String>,
}

impl UsbNames {
    /// Parse the classic `usb.ids` text format.
    pub fn from_text(text: &str) -> Self {
        let mut db = UsbNames::default();
        let mut vendor: Option<u16> = None;
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('C') {
                vendor = None;
                continue;
            }
            let depth = line.len() - line.trim_start_matches('\t').len();
            let rest = line.trim_start_matches('\t').trim();
            let mut it = rest.splitn(2, char::is_whitespace);
            let Some(id) = it.next().and_then(|s| u16::from_str_radix(s, 16).ok()) else {
                continue;
            };
            let name = it.next().unwrap_or("").trim();
            match depth {
                0 => {
                    vendor = Some(id);
                    db.vendors.insert(id, name.to_string());
                }
                1 => {
                    if let Some(v) = vendor {
                        db.products.insert((v, id), name.to_string());
                    }
                }
                _ => {}
            }
        }
        db
    }

    /// Load `usb.ids` from the usual locations.
    pub fn load(fs: &ReadOnlyRoot) -> Option<Self> {
        const CANDIDATES: [&str; 4] = [
            "/usr/share/misc/usb.ids",
            "/usr/share/hwdata/usb.ids",
            "/var/lib/usbutils/usb.ids",
            "/usr/share/usb.ids",
        ];
        for path in CANDIDATES {
            if let Some(text) = fs.read_string_opt(Path::new(path)) {
                let db = Self::from_text(&text);
                if !db.vendors.is_empty() {
                    return Some(db);
                }
            }
        }
        None
    }

    /// Vendor name.
    pub fn vendor(&self, id: u16) -> Option<&str> {
        self.vendors.get(&id).map(String::as_str)
    }

    /// Product name.
    pub fn product(&self, vendor: u16, product: u16) -> Option<&str> {
        self.products.get(&(vendor, product)).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usb_ids() {
        let text = "1d6b  Linux Foundation\n\t0001  1.1 root hub\n\t0002  2.0 root hub\n046d  Logitech\n\tc52b  Unifying Receiver\n";
        let db = UsbNames::from_text(text);
        assert_eq!(db.vendor(0x1d6b), Some("Linux Foundation"));
        assert_eq!(db.product(0x1d6b, 0x0002), Some("2.0 root hub"));
        assert_eq!(db.product(0x046d, 0xc52b), Some("Unifying Receiver"));
    }

    #[test]
    fn builtin_usb_vendors() {
        assert_eq!(vendor_name(0x2e8a), Some("Raspberry Pi"));
        assert_eq!(vendor_name(0xffff), None);
    }
}
