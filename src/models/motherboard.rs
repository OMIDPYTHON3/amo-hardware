//! Motherboard, firmware, PCI/USB topology, displays and audio models.

use crate::models::ids::PciId;
use serde::{Deserialize, Serialize};

/// DMI / SMBIOS strings exposed through `/sys/class/dmi/id`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DmiInfo {
    /// BIOS vendor.
    pub bios_vendor: Option<String>,
    /// BIOS version.
    pub bios_version: Option<String>,
    /// BIOS release date.
    pub bios_date: Option<String>,
    /// Board vendor.
    pub board_vendor: Option<String>,
    /// Board name.
    pub board_name: Option<String>,
    /// Board version.
    pub board_version: Option<String>,
    /// Board serial.
    pub board_serial: Option<String>,
    /// Product name.
    pub product_name: Option<String>,
    /// Product family.
    pub product_family: Option<String>,
    /// Product version.
    pub product_version: Option<String>,
    /// Product serial.
    pub product_serial: Option<String>,
    /// Product UUID.
    pub product_uuid: Option<String>,
    /// System vendor.
    pub sys_vendor: Option<String>,
    /// Chassis vendor.
    pub chassis_vendor: Option<String>,
    /// Chassis type (numeric SMBIOS code).
    pub chassis_type: Option<String>,
    /// Chassis version.
    pub chassis_version: Option<String>,
    /// Chassis serial.
    pub chassis_serial: Option<String>,
}

/// Processor entry from the raw SMBIOS table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmbiosProcessor {
    /// Socket designation.
    pub socket: Option<String>,
    /// Manufacturer.
    pub manufacturer: Option<String>,
    /// Version string.
    pub version: Option<String>,
    /// Maximum speed (MHz).
    pub max_speed: Option<u64>,
    /// Current speed (MHz).
    pub current_speed: Option<u64>,
    /// Core count.
    pub core_count: Option<u32>,
    /// Thread count.
    pub thread_count: Option<u32>,
}

/// Memory device entry from the raw SMBIOS table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmbiosMemoryDevice {
    /// Locator.
    pub locator: Option<String>,
    /// Bank locator.
    pub bank: Option<String>,
    /// Manufacturer.
    pub manufacturer: Option<String>,
    /// Part number.
    pub part_number: Option<String>,
    /// Serial.
    pub serial: Option<String>,
    /// Size in bytes (0 when the slot is empty).
    pub size_bytes: u64,
    /// Type string (`DDR4`, ...).
    pub memory_type: Option<String>,
    /// Form factor.
    pub form_factor: Option<String>,
    /// Speed in MT/s.
    pub speed_mts: Option<u64>,
    /// Configured speed in MT/s.
    pub configured_speed_mts: Option<u64>,
    /// Rank.
    pub rank: Option<u32>,
    /// Configured voltage.
    pub voltage: Option<f64>,
}

/// Cache entry from the raw SMBIOS table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmbiosCache {
    /// Socket/designation.
    pub designation: Option<String>,
    /// Level (L1, L2, L3).
    pub level: u32,
    /// Type (`data`, `instruction`, `unified`).
    pub kind: Option<String>,
    /// Installed size.
    pub size_bytes: Option<u64>,
    /// Associativity.
    pub associativity: Option<String>,
}

/// Parsed SMBIOS information.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SmbiosInfo {
    /// SMBIOS version (`3.4`).
    pub version: Option<String>,
    /// BIOS vendor/version from structure 0.
    pub bios_vendor: Option<String>,
    /// BIOS version.
    pub bios_version: Option<String>,
    /// BIOS release date.
    pub bios_date: Option<String>,
    /// System manufacturer.
    pub system_manufacturer: Option<String>,
    /// System product name.
    pub system_product: Option<String>,
    /// Processors.
    pub processors: Vec<SmbiosProcessor>,
    /// Memory devices.
    pub memory_devices: Vec<SmbiosMemoryDevice>,
    /// Caches.
    pub caches: Vec<SmbiosCache>,
    /// Physical memory array error correction.
    pub error_correction: Option<String>,
    /// Number of memory slots.
    pub memory_slots: Option<u32>,
}

/// Chipset identification (host bridge).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChipsetInfo {
    /// Vendor name.
    pub vendor: Option<String>,
    /// Model name.
    pub model: Option<String>,
    /// PCI ids.
    pub pci_id: Option<PciId>,
    /// Kernel driver.
    pub driver: Option<String>,
}

/// One PCI device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PciDevice {
    /// Address (`0000:00:1f.3`).
    pub address: String,
    /// Vendor id.
    pub vendor_id: u16,
    /// Device id.
    pub device_id: u16,
    /// Subsystem ids.
    pub subsystem: Option<(u16, u16)>,
    /// Class code (24 bit).
    pub class_code: u32,
    /// Class name (`Display controller`).
    pub class_name: String,
    /// Subclass name (`VGA compatible controller`).
    pub subclass_name: String,
    /// Vendor name.
    pub vendor_name: Option<String>,
    /// Device name.
    pub device_name: Option<String>,
    /// Kernel driver.
    pub driver: Option<String>,
    /// Revision.
    pub revision: Option<u8>,
    /// NUMA node.
    pub numa_node: Option<i32>,
    /// IRQ.
    pub irq: Option<u32>,
}

/// One USB device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsbDevice {
    /// Bus number.
    pub bus: Option<u32>,
    /// Device number.
    pub device: Option<u32>,
    /// Vendor id.
    pub vendor_id: u16,
    /// Product id.
    pub product_id: u16,
    /// Vendor name.
    pub vendor_name: Option<String>,
    /// Product name.
    pub product_name: Option<String>,
    /// Manufacturer string.
    pub manufacturer: Option<String>,
    /// Product string.
    pub product: Option<String>,
    /// Serial.
    pub serial: Option<String>,
    /// Speed (Mbit/s).
    pub speed: Option<u64>,
    /// USB version (`2.10`, `3.20`).
    pub usb_version: Option<String>,
    /// Device class code.
    pub class: Option<u8>,
    /// Kernel driver.
    pub driver: Option<String>,
    /// Port path (`1-1.2`).
    pub port_path: String,
}

/// A connected display (EDID).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayInfo {
    /// DRM connector (`card0-HDMI-A-1`).
    pub connector: String,
    /// Connection status.
    pub status: Option<String>,
    /// Manufacturer (PnP id decoded to name).
    pub manufacturer: Option<String>,
    /// Manufacturer PnP id.
    pub manufacturer_id: Option<String>,
    /// Model name.
    pub model: Option<String>,
    /// Serial number.
    pub serial: Option<String>,
    /// Production year.
    pub year: Option<u32>,
    /// Production week.
    pub week: Option<u32>,
    /// Physical size in cm (diagonal).
    pub size_cm: Option<f64>,
    /// Preferred mode (`1920x1080 @ 60 Hz`).
    pub preferred_mode: Option<String>,
    /// EDID version.
    pub edid_version: Option<String>,
    /// Digital input.
    pub digital: Option<bool>,
}

/// Audio device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioDevice {
    /// Card id (`card0`).
    pub card: String,
    /// Card id string.
    pub id: Option<String>,
    /// Human name.
    pub name: Option<String>,
    /// Driver.
    pub driver: Option<String>,
    /// PCI ids when applicable.
    pub pci_id: Option<PciId>,
}

/// Motherboard / hardware inventory.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MotherboardInventory {
    /// DMI strings.
    pub dmi: Option<DmiInfo>,
    /// Raw SMBIOS structures.
    pub smbios: Option<SmbiosInfo>,
    /// Chipset.
    pub chipset: Option<ChipsetInfo>,
    /// PCI devices.
    pub pci_devices: Vec<PciDevice>,
    /// USB devices.
    pub usb_devices: Vec<UsbDevice>,
    /// Displays.
    pub displays: Vec<DisplayInfo>,
    /// Audio devices.
    pub audio_devices: Vec<AudioDevice>,
    /// True when the full `pci.ids` database was available.
    pub pci_name_database: bool,
    /// True when the full `usb.ids` database was available.
    pub usb_name_database: bool,
}
