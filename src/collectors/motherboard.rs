//! Motherboard collector: DMI strings, raw SMBIOS, PCI and USB topology,
//! displays (EDID) and audio devices.

use crate::collectors::Ctx;
use crate::edid;
use crate::models::ids::PciId;
use crate::models::motherboard::{
    AudioDevice, ChipsetInfo, DisplayInfo, DmiInfo, MotherboardInventory, PciDevice, UsbDevice,
};
use crate::vendor::pci::resolve_vendor_name;

/// Collect motherboard, firmware and bus information.
pub fn collect_inventory(ctx: &Ctx) -> MotherboardInventory {
    let fs = ctx.fs;
    let dmi_dir = fs.sys_path("class/dmi/id");
    let read = |name: &str| fs.read_trimmed(&dmi_dir.join(name));
    let dmi = if dmi_dir.exists() {
        Some(DmiInfo {
            bios_vendor: read("bios_vendor"),
            bios_version: read("bios_version"),
            bios_date: read("bios_date"),
            board_vendor: read("board_vendor"),
            board_name: read("board_name"),
            board_version: read("board_version"),
            board_serial: read("board_serial"),
            product_name: read("product_name"),
            product_family: read("product_family"),
            product_version: read("product_version"),
            product_serial: read("product_serial"),
            product_uuid: read("product_uuid"),
            sys_vendor: read("sys_vendor"),
            chassis_vendor: read("chassis_vendor"),
            chassis_type: read("chassis_type"),
            chassis_version: read("chassis_version"),
            chassis_serial: read("chassis_serial"),
        })
    } else {
        None
    };

    let smbios = crate::smbios::parse(fs);
    let pci_devices = read_pci_devices(ctx);
    let chipset = pci_devices
        .iter()
        .find(|d| (d.class_code >> 16) & 0xFF == 0x06 && (d.class_code >> 8) & 0xFF == 0x00)
        .map(|d| ChipsetInfo {
            vendor: d.vendor_name.clone(),
            model: d.device_name.clone(),
            pci_id: Some(crate::models::ids::PciId {
                vendor: d.vendor_id,
                device: d.device_id,
                subsystem_vendor: d.subsystem.map(|s| s.0),
                subsystem_device: d.subsystem.map(|s| s.1),
            }),
            driver: d.driver.clone(),
        });

    MotherboardInventory {
        dmi,
        smbios,
        chipset,
        usb_devices: read_usb_devices(ctx),
        displays: read_displays(ctx),
        audio_devices: read_audio_devices(ctx, &pci_devices),
        pci_name_database: ctx.pci_names.is_some(),
        usb_name_database: ctx.usb_names.is_some(),
        pci_devices,
    }
}

fn read_pci_devices(ctx: &Ctx) -> Vec<PciDevice> {
    let fs = ctx.fs;
    let mut out = Vec::new();
    for dir in fs.read_dir_opt(&fs.sys_path("bus/pci/devices")) {
        let Some(address) = dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            continue;
        };
        let hex = |name: &str| {
            fs.read_trimmed(&dir.join(name))
                .and_then(|v| crate::util::parsers::parse_hex(&v))
        };
        let Some(vendor_id) = hex("vendor").map(|v| v as u16) else {
            continue;
        };
        let device_id = hex("device").unwrap_or(0) as u16;
        let subsystem_vendor = hex("subsystem_vendor").map(|v| v as u16);
        let subsystem_device = hex("subsystem_device").map(|v| v as u16);
        let class_code = hex("class").unwrap_or(0) as u32;
        let (class_name, subclass_name) = pci_class_name(class_code);
        let vendor_name = resolve_vendor_name(vendor_id, ctx.pci_names);
        let device_name = ctx
            .pci_names
            .and_then(|db| db.device(vendor_id, device_id).map(str::to_string));
        out.push(PciDevice {
            address,
            vendor_id,
            device_id,
            subsystem: subsystem_vendor.zip(subsystem_device),
            class_code,
            class_name,
            subclass_name,
            vendor_name,
            device_name,
            driver: fs.driver_name(&dir),
            revision: hex("revision").map(|v| v as u8),
            numa_node: fs
                .read_trimmed(&dir.join("numa_node"))
                .and_then(|v| v.parse().ok()),
            irq: fs.read_u64(&dir.join("irq")).map(|v| v as u32),
        });
    }
    out
}

fn read_usb_devices(ctx: &Ctx) -> Vec<UsbDevice> {
    let fs = ctx.fs;
    let mut out = Vec::new();
    for dir in fs.read_dir_opt(&fs.sys_path("bus/usb/devices")) {
        let Some(port_path) = dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            continue;
        };
        let Some(vendor_id) = fs
            .read_trimmed(&dir.join("idVendor"))
            .and_then(|v| u16::from_str_radix(&v, 16).ok())
        else {
            continue;
        };
        let product_id = fs
            .read_trimmed(&dir.join("idProduct"))
            .and_then(|v| u16::from_str_radix(&v, 16).ok())
            .unwrap_or(0);
        out.push(UsbDevice {
            bus: fs.read_u64(&dir.join("busnum")).map(|v| v as u32),
            device: fs.read_u64(&dir.join("devnum")).map(|v| v as u32),
            vendor_id,
            product_id,
            vendor_name: fs
                .read_trimmed(&dir.join("manufacturer"))
                .or_else(|| {
                    ctx.usb_names
                        .and_then(|db| db.vendor(vendor_id).map(str::to_string))
                })
                .or_else(|| crate::vendor::usb::vendor_name(vendor_id).map(str::to_string)),
            product_name: fs.read_trimmed(&dir.join("product")).or_else(|| {
                ctx.usb_names
                    .and_then(|db| db.product(vendor_id, product_id).map(str::to_string))
            }),
            manufacturer: fs.read_trimmed(&dir.join("manufacturer")),
            product: fs.read_trimmed(&dir.join("product")),
            serial: fs.read_trimmed(&dir.join("serial")),
            speed: fs.read_f64(&dir.join("speed")).map(|v| v.round() as u64),
            usb_version: fs.read_trimmed(&dir.join("version")),
            class: fs.read_u64(&dir.join("bDeviceClass")).map(|v| v as u8),
            driver: fs.driver_name(&dir),
            port_path,
        });
    }
    out
}

fn read_displays(ctx: &Ctx) -> Vec<DisplayInfo> {
    let fs = ctx.fs;
    let mut out = Vec::new();
    for dir in fs.read_dir_opt(&fs.sys_path("class/drm")) {
        let Some(connector) = dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            continue;
        };
        // Connectors look like card0-HDMI-A-1; cardN are GPU nodes.
        if !connector.contains('-') || !connector.starts_with("card") {
            continue;
        }
        let status = fs.read_trimmed(&dir.join("status"));
        let edid_path = dir.join("edid");
        let info = fs
            .read_bytes_opt(&edid_path)
            .and_then(|bytes| edid::parse(&bytes));
        out.push(DisplayInfo {
            connector,
            status,
            manufacturer: info.as_ref().and_then(|i| i.manufacturer.clone()),
            manufacturer_id: info.as_ref().map(|i| i.manufacturer_id.clone()),
            model: info.as_ref().and_then(|i| i.model.clone()),
            serial: info.as_ref().and_then(|i| i.serial.map(|s| s.to_string())),
            year: info.as_ref().and_then(|i| i.year),
            week: info.as_ref().and_then(|i| i.week),
            size_cm: info.as_ref().and_then(|i| i.size_cm),
            preferred_mode: info
                .as_ref()
                .and_then(|i| i.preferred_mode)
                .map(|m| m.label()),
            edid_version: info.as_ref().and_then(|i| i.version.clone()),
            digital: info.as_ref().and_then(|i| i.digital),
        });
    }
    out
}

fn read_audio_devices(ctx: &Ctx, pci: &[PciDevice]) -> Vec<AudioDevice> {
    let fs = ctx.fs;
    let mut out = Vec::new();
    if let Some(text) = fs.read_string_opt(&fs.proc_path("asound/cards")) {
        for line in text.lines() {
            // " 0 [PCH            ]: HDA-Intel - HDA Intel PCH"
            let Some((num, rest)) = line.split_once('[') else {
                continue;
            };
            let Ok(number) = num.trim().parse::<u32>() else {
                continue;
            };
            let Some((id, rest)) = rest.split_once(']') else {
                continue;
            };
            let Some((driver, name)) = rest.trim_start_matches(':').split_once(" - ") else {
                continue;
            };
            let id = id.trim().to_string();
            out.push(AudioDevice {
                card: format!("card{number}"),
                id: Some(id.clone()),
                name: Some(name.trim().to_string()),
                driver: Some(driver.trim().to_string()),
                pci_id: find_audio_pci(pci, &id),
            });
        }
    }
    if out.is_empty() {
        out = pci
            .iter()
            .filter(|d| {
                let base = (d.class_code >> 16) & 0xFF;
                base == 0x04
            })
            .map(|d| AudioDevice {
                card: format!("pci-{}", d.address),
                id: None,
                name: d.device_name.clone().or_else(|| d.vendor_name.clone()),
                driver: d.driver.clone(),
                pci_id: Some(PciId {
                    vendor: d.vendor_id,
                    device: d.device_id,
                    subsystem_vendor: d.subsystem.map(|s| s.0),
                    subsystem_device: d.subsystem.map(|s| s.1),
                }),
            })
            .collect();
    }
    out
}

fn find_audio_pci(pci: &[PciDevice], card_id: &str) -> Option<PciId> {
    let id = card_id.to_ascii_lowercase();
    pci.iter()
        .find(|d| {
            let base = (d.class_code >> 16) & 0xFF;
            base == 0x04
                && d.driver
                    .as_deref()
                    .is_some_and(|drv| drv.to_ascii_lowercase().contains(&id))
        })
        .or_else(|| pci.iter().find(|d| (d.class_code >> 16) & 0xFF == 0x04))
        .map(|d| PciId {
            vendor: d.vendor_id,
            device: d.device_id,
            subsystem_vendor: d.subsystem.map(|s| s.0),
            subsystem_device: d.subsystem.map(|s| s.1),
        })
}

/// Human-readable PCI class and subclass names.
pub fn pci_class_name(class: u32) -> (String, String) {
    let base = (class >> 16) & 0xFF;
    let sub = (class >> 8) & 0xFF;
    let class_name = match base {
        0x00 => "Unclassified",
        0x01 => "Mass storage controller",
        0x02 => "Network controller",
        0x03 => "Display controller",
        0x04 => "Multimedia controller",
        0x05 => "Memory controller",
        0x06 => "Bridge",
        0x07 => "Communication controller",
        0x08 => "System peripheral",
        0x09 => "Input device controller",
        0x0A => "Docking station",
        0x0B => "Processor",
        0x0C => "Serial bus controller",
        0x0D => "Wireless controller",
        0x0E => "Intelligent controller",
        0x0F => "Satellite communications controller",
        0x10 => "Encryption controller",
        0x11 => "Signal processing controller",
        0x12 => "Processing accelerators",
        0x13 => "Non-essential instrumentation",
        0x40 => "Coprocessor",
        _ => "Unknown",
    };
    let subclass = match (base, sub) {
        (0x01, 0x00) => "SCSI storage controller",
        (0x01, 0x01) => "IDE interface",
        (0x01, 0x05) => "ATA interface",
        (0x01, 0x06) => "SATA controller",
        (0x01, 0x07) => "Serial Attached SCSI controller",
        (0x01, 0x08) => "Non-volatile memory controller",
        (0x02, 0x00) => "Ethernet controller",
        (0x02, 0x80) => "Network controller",
        (0x03, 0x00) => "VGA compatible controller",
        (0x03, 0x01) => "XGA compatible controller",
        (0x03, 0x02) => "3D controller",
        (0x04, 0x00) => "Multimedia video controller",
        (0x04, 0x01) => "Multimedia audio controller",
        (0x04, 0x03) => "Audio device",
        (0x05, 0x00) => "RAM memory",
        (0x06, 0x00) => "Host bridge",
        (0x06, 0x01) => "ISA bridge",
        (0x06, 0x04) => "PCI bridge",
        (0x06, 0x05) => "Memory controller",
        (0x0C, 0x03) => "USB controller",
        (0x0C, 0x05) => "SMBus",
        (0x0D, 0x11) => "Bluetooth",
        _ => "Unknown",
    };
    (class_name.to_string(), subclass.to_string())
}

/// True when the path looks like a connector (not a card node).
pub fn is_connector(name: &str) -> bool {
    name.starts_with("card") && name.contains('-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_names() {
        assert_eq!(
            pci_class_name(0x030000),
            (
                "Display controller".into(),
                "VGA compatible controller".into()
            )
        );
        assert_eq!(
            pci_class_name(0x020000),
            ("Network controller".into(), "Ethernet controller".into())
        );
        assert_eq!(
            pci_class_name(0x010802),
            (
                "Mass storage controller".into(),
                "Non-volatile memory controller".into()
            )
        );
        assert_eq!(
            pci_class_name(0x0C0330),
            ("Serial bus controller".into(), "USB controller".into())
        );
        assert_eq!(
            pci_class_name(0x060000),
            ("Bridge".into(), "Host bridge".into())
        );
    }

    #[test]
    fn connectors() {
        assert!(is_connector("card0-HDMI-A-1"));
        assert!(!is_connector("card0"));
        assert!(!is_connector("renderD128"));
    }
}
