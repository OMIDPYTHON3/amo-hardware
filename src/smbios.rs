//! Raw SMBIOS / DMI table parser.
//!
//! Reads `/sys/firmware/dmi/tables/DMI` (read-only) and decodes the structures
//! the kernel exposes there: BIOS, system, board, chassis, processors, caches,
//! physical memory arrays and memory devices. This duplicates nothing that the
//! kernel already parses for `/sys/class/dmi/id`, but adds the structures that
//! are only available in the raw table (DIMMs, caches, sockets).

use crate::fs::ReadOnlyRoot;
use crate::models::motherboard::{SmbiosCache, SmbiosInfo, SmbiosMemoryDevice, SmbiosProcessor};
use std::path::Path;

/// One raw SMBIOS structure.
#[derive(Debug, Clone, PartialEq)]
pub struct Structure {
    /// Structure type.
    pub kind: u8,
    /// Handle.
    pub handle: u16,
    /// Formatted area (including the 4-byte header).
    pub data: Vec<u8>,
    /// String set (index 1 = first string).
    pub strings: Vec<String>,
}

impl Structure {
    /// Byte at an offset in the formatted area.
    pub fn u8_at(&self, offset: usize) -> Option<u8> {
        self.data.get(offset).copied()
    }

    /// Little-endian u16 at an offset.
    pub fn u16_at(&self, offset: usize) -> Option<u16> {
        let b = self.data.get(offset..offset + 2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    /// Little-endian u32 at an offset.
    pub fn u32_at(&self, offset: usize) -> Option<u32> {
        let b = self.data.get(offset..offset + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// String referenced by a 1-based index (0 or out of range = None).
    pub fn string(&self, index: u8) -> Option<&str> {
        if index == 0 {
            return None;
        }
        self.strings.get(index as usize - 1).map(String::as_str)
    }

    fn cleanup_string(s: &str) -> Option<String> {
        let s = s.trim();
        if s.is_empty() || s == "To Be Filled By O.E.M." || s == "Not Specified" {
            None
        } else {
            Some(s.to_string())
        }
    }

    /// String at an offset, cleaned up.
    pub fn string_at(&self, offset: usize) -> Option<String> {
        self.u8_at(offset)
            .and_then(|idx| self.string(idx))
            .and_then(Self::cleanup_string)
    }
}

/// Parse a raw SMBIOS table into structures, stopping at malformed data.
pub fn parse_structures(data: &[u8]) -> Vec<Structure> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    while offset + 4 <= data.len() {
        let kind = data[offset];
        let len = data[offset + 1] as usize;
        if kind == 127 || len < 4 || offset + len > data.len() {
            break;
        }
        let handle = u16::from_le_bytes([data[offset + 2], data[offset + 3]]);
        let formatted = &data[offset..offset + len];
        let mut pos = offset + len;
        let mut strings = Vec::new();
        loop {
            if pos >= data.len() {
                break;
            }
            if data[pos] == 0 {
                // Strings are never empty: a NUL here is the second half of
                // the double-NUL terminator.
                pos += 1;
                break;
            }
            let start = pos;
            while pos < data.len() && data[pos] != 0 {
                pos += 1;
            }
            let s = String::from_utf8_lossy(&data[start..pos]).into_owned();
            strings.push(s);
            if pos < data.len() {
                pos += 1;
            }
        }
        out.push(Structure {
            kind,
            handle,
            data: formatted.to_vec(),
            strings,
        });
        offset = pos;
    }
    out
}

/// Read and parse the raw SMBIOS table from the kernel.
pub fn read_table(fs: &ReadOnlyRoot) -> Option<Vec<Structure>> {
    let bytes = fs.read_bytes_opt(&fs.sys_path("firmware/dmi/tables/DMI"))?;
    let structures = parse_structures(&bytes);
    if structures.is_empty() {
        None
    } else {
        Some(structures)
    }
}

/// SMBIOS version from the entry point, e.g. `3.4`.
pub fn version(fs: &ReadOnlyRoot) -> Option<String> {
    let bytes = fs.read_bytes_opt(&fs.sys_path("firmware/dmi/tables/smbios_entry_point"))?;
    let major = *bytes.get(7)?;
    let minor = *bytes.get(8)?;
    Some(format!("{major}.{minor}"))
}

/// Parse the whole SMBIOS table into the public model.
pub fn parse(fs: &ReadOnlyRoot) -> Option<SmbiosInfo> {
    let structures = read_table(fs)?;
    let mut info = SmbiosInfo {
        version: version(fs),
        ..Default::default()
    };
    for s in &structures {
        match s.kind {
            0 => {
                info.bios_vendor = s.string_at(0x04);
                info.bios_version = s.string_at(0x05);
                info.bios_date = s.string_at(0x08);
            }
            1 => {
                info.system_manufacturer = s.string_at(0x04);
                info.system_product = s.string_at(0x05);
            }
            4 => {
                info.processors.push(SmbiosProcessor {
                    socket: s.string_at(0x04),
                    manufacturer: s.string_at(0x07),
                    version: s.string_at(0x10),
                    max_speed: s.u16_at(0x14).map(u64::from),
                    current_speed: s.u16_at(0x16).map(u64::from),
                    core_count: s
                        .u16_at(0x23)
                        .map(u32::from)
                        .or_else(|| s.u8_at(0x23).map(u32::from)),
                    thread_count: s
                        .u16_at(0x25)
                        .map(u32::from)
                        .or_else(|| s.u8_at(0x25).map(u32::from)),
                });
            }
            7 => {
                let designation = s.string_at(0x04);
                let level = designation
                    .as_deref()
                    .and_then(|d| d.strip_prefix('L'))
                    .and_then(|d| d.chars().next())
                    .and_then(|c| c.to_digit(10))
                    .unwrap_or(0);
                let size = cache_size(s);
                let kind = match s.u8_at(0x11) {
                    Some(3) => Some("instruction".to_string()),
                    Some(4) => Some("data".to_string()),
                    Some(5) => Some("unified".to_string()),
                    _ => None,
                };
                let associativity = match s.u8_at(0x12) {
                    Some(1) => Some("other"),
                    Some(2) => Some("unknown"),
                    Some(3) => Some("direct mapped"),
                    Some(4) => Some("2-way set associative"),
                    Some(5) => Some("4-way set associative"),
                    Some(6) => Some("fully associative"),
                    Some(7) => Some("8-way set associative"),
                    Some(8) => Some("16-way set associative"),
                    Some(9) => Some("12-way set associative"),
                    Some(10) => Some("24-way set associative"),
                    Some(11) => Some("32-way set associative"),
                    Some(12) => Some("48-way set associative"),
                    Some(13) => Some("64-way set associative"),
                    Some(14) => Some("20-way set associative"),
                    _ => None,
                }
                .map(str::to_string);
                info.caches.push(SmbiosCache {
                    designation,
                    level,
                    kind,
                    size_bytes: size,
                    associativity,
                });
            }
            16 => {
                info.error_correction = match s.u8_at(0x06) {
                    Some(1) => Some("Other".into()),
                    Some(2) => Some("Unknown".into()),
                    Some(3) => Some("None".into()),
                    Some(4) => Some("Parity".into()),
                    Some(5) => Some("Single-bit ECC".into()),
                    Some(6) => Some("Multi-bit ECC".into()),
                    Some(7) => Some("CRC".into()),
                    _ => None,
                };
                info.memory_slots = s.u16_at(0x0D).map(u32::from);
            }
            17 => {
                if let Some(dev) = memory_device(s) {
                    info.memory_devices.push(dev);
                }
            }
            _ => {}
        }
    }
    Some(info)
}

fn cache_size(s: &Structure) -> Option<u64> {
    let installed = s.u16_at(0x09)?;
    if installed == 0xFFFF {
        return s.u32_at(0x17).map(|v| v as u64 * 1024);
    }
    if installed & 0x8000 != 0 {
        Some((installed & 0x7FFF) as u64 * 64 * 1024)
    } else {
        Some(installed as u64 * 1024)
    }
}

fn memory_device(s: &Structure) -> Option<SmbiosMemoryDevice> {
    let size_raw = s.u16_at(0x0C)?;
    let size_bytes: u64 = if size_raw == 0x7FFF {
        s.u32_at(0x1C).map(|v| v as u64 * 1024 * 1024).unwrap_or(0)
    } else if size_raw & 0x8000 != 0 {
        (size_raw & 0x7FFF) as u64 * 1024
    } else {
        size_raw as u64 * 1024 * 1024
    };
    let memory_type = match s.u8_at(0x12) {
        Some(0x01) => Some("Other".into()),
        Some(0x02) => Some("Unknown".into()),
        Some(0x03) => Some("DRAM".into()),
        Some(0x04) => Some("EDRAM".into()),
        Some(0x05) => Some("VRAM".into()),
        Some(0x06) => Some("SRAM".into()),
        Some(0x07) => Some("RAM".into()),
        Some(0x0F) => Some("SDRAM".into()),
        Some(0x11) => Some("RDRAM".into()),
        Some(0x12) => Some("DDR".into()),
        Some(0x13) => Some("DDR2".into()),
        Some(0x14) => Some("DDR2 FB-DIMM".into()),
        Some(0x18) => Some("DDR3".into()),
        Some(0x19) => Some("FBD2".into()),
        Some(0x1A) => Some("DDR4".into()),
        Some(0x1B) => Some("LPDDR".into()),
        Some(0x1C) => Some("LPDDR2".into()),
        Some(0x1D) => Some("LPDDR3".into()),
        Some(0x1E) => Some("LPDDR4".into()),
        Some(0x1F) => Some("LPDDR4X".into()),
        Some(0x20) => Some("DDR5".into()),
        Some(0x21) => Some("LPDDR5".into()),
        Some(0x22) => Some("HBM3".into()),
        Some(other) => Some(format!("type 0x{other:02x}")),
        None => None,
    };
    let form_factor = match s.u8_at(0x0E) {
        Some(0x01) => Some("Other".into()),
        Some(0x02) => Some("Unknown".into()),
        Some(0x03) => Some("SIMM".into()),
        Some(0x05) => Some("Chip".into()),
        Some(0x09) => Some("DIMM".into()),
        Some(0x0B) => Some("Row of chips".into()),
        Some(0x0D) => Some("SODIMM".into()),
        Some(0x0F) => Some("FB-DIMM".into()),
        Some(0x10) => Some("Die".into()),
        _ => None,
    };
    Some(SmbiosMemoryDevice {
        locator: s.string_at(0x10),
        bank: s.string_at(0x11),
        manufacturer: s.string_at(0x17),
        part_number: s.string_at(0x1A),
        serial: s.string_at(0x18),
        size_bytes,
        memory_type,
        form_factor,
        speed_mts: s.u16_at(0x15).map(u64::from).filter(|v| *v != 0),
        configured_speed_mts: s.u16_at(0x20).map(u64::from).filter(|v| *v != 0),
        rank: s.u8_at(0x1B).map(|a| (a & 0x0F) as u32).filter(|r| *r > 0),
        voltage: s
            .u16_at(0x26)
            .map(|mv| mv as f64 / 1000.0)
            .filter(|v| *v > 0.0),
    })
}

/// Read a file from the DMI tables directory.
pub fn table_path(fs: &ReadOnlyRoot, name: &str) -> std::path::PathBuf {
    fs.sys_path(Path::new("firmware/dmi/tables").join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal SMBIOS table: type 0 BIOS, type 1 System, type 17 DIMM, end.
    fn sample_table() -> Vec<u8> {
        let mut data = Vec::new();
        // Type 0, length 0x12, handle 0
        let mut s0 = vec![0u8, 0x12, 0, 0];
        s0.extend_from_slice(&[0u8; 0x12 - 4]);
        s0[0x04] = 1; // vendor string
        s0[0x05] = 2; // version string
        data.extend_from_slice(&s0);
        data.extend_from_slice(b"ACME BIOS\0");
        data.extend_from_slice(b"1.2.3\0");
        data.push(0);
        // Type 17 memory device
        let mut s17 = vec![17u8, 0x28, 1, 0];
        s17.resize(0x28, 0);
        s17[0x0C..0x0E].copy_from_slice(&16384u16.to_le_bytes()); // 16 GiB
        s17[0x12] = 0x1A; // DDR4
        s17[0x15..0x17].copy_from_slice(&3200u16.to_le_bytes());
        s17[0x10] = 1; // locator
        s17[0x17] = 2; // manufacturer
        s17[0x1A] = 3; // part number
        s17[0x1B] = 2; // rank 2
        data.extend_from_slice(&s17);
        data.extend_from_slice(b"DIMM_A1\0");
        data.extend_from_slice(b"ACME Memory\0");
        data.extend_from_slice(b"ACM-3200-16G\0");
        data.push(0);
        // End of table
        data.extend_from_slice(&[127, 4, 0, 0]);
        data
    }

    #[test]
    fn parses_structures_and_strings() {
        let structures = parse_structures(&sample_table());
        assert_eq!(structures.len(), 2); // end-of-table marker is not included
        assert_eq!(structures[0].kind, 0);
        assert_eq!(structures[0].string_at(0x04).as_deref(), Some("ACME BIOS"));
        let dimm = &structures[1];
        assert_eq!(dimm.string_at(0x10).as_deref(), Some("DIMM_A1"));
        assert_eq!(dimm.u16_at(0x15), Some(3200));
    }

    #[test]
    fn truncated_table_does_not_panic() {
        let data = sample_table();
        for cut in 0..data.len() {
            let _ = parse_structures(&data[..cut]);
        }
    }
}
