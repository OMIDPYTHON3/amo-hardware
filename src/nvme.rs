//! Read-only NVMe SMART / health log access.
//!
//! This module opens a block device node read-only and issues exactly one
//! admin command: *Get Log Page* for the SMART / Health Information log
//! (log id 0x02). It never writes to the device, never changes settings and
//! never sends a command with a write opcode.
//!
//! The ioctl requires `CAP_SYS_ADMIN` (typically root); without it the open or
//! ioctl fails with `EACCES` and callers report `permission_denied`.

use std::ffi::CString;
use std::io;
use std::path::Path;

/// NVMe admin command structure (`linux/nvme_ioctl.h`).
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
struct NvmeAdminCmd {
    opcode: u8,
    flags: u8,
    rsvd1: u16,
    nsid: u32,
    cdw2: u32,
    cdw3: u32,
    metadata: u64,
    addr: u64,
    metadata_len: u32,
    data_len: u32,
    cdw10: u32,
    cdw11: u32,
    cdw12: u32,
    cdw13: u32,
    cdw14: u32,
    cdw15: u32,
    timeout_ms: u32,
    result: u32,
}

/// `_IOWR('N', 0x41, struct nvme_admin_cmd)`.
const NVME_IOCTL_ADMIN_CMD: libc::c_ulong = 0xC048_4E41;
/// Admin opcode: Get Log Page.
const NVME_ADMIN_GET_LOG_PAGE: u8 = 0x02;
/// SMART / Health Information log id.
const NVME_LOG_SMART: u32 = 0x02;

/// SMART / Health Information log page (parsed).
#[derive(Debug, Clone, PartialEq)]
pub struct NvmeSmart {
    /// Critical warning bitmask.
    pub critical_warning: u8,
    /// Composite temperature in °C, when a sensor is present.
    pub temperature_c: Option<f64>,
    /// Available spare capacity (%).
    pub available_spare: f64,
    /// Spare capacity threshold (%).
    pub available_spare_threshold: f64,
    /// Percentage of endurance used.
    pub percentage_used: f64,
    /// Data units read (512-byte units, reported in thousands).
    pub data_units_read: u128,
    /// Data units written.
    pub data_units_written: u128,
    /// Host read commands.
    pub host_read_commands: u128,
    /// Host write commands.
    pub host_write_commands: u128,
    /// Controller busy time (minutes).
    pub controller_busy_time: u128,
    /// Power cycles.
    pub power_cycles: u128,
    /// Power-on hours.
    pub power_on_hours: u128,
    /// Unsafe shutdowns.
    pub unsafe_shutdowns: u128,
    /// Media and data integrity errors.
    pub media_errors: u128,
    /// Error information log entries.
    pub error_log_entries: u128,
}

fn le128(buf: &[u8], offset: usize) -> u128 {
    let Some(slice) = buf.get(offset..offset + 16) else {
        return 0;
    };
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(slice);
    u128::from_le_bytes(bytes)
}

fn le16(buf: &[u8], offset: usize) -> Option<u16> {
    let b = buf.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

/// Saturating conversion of a 128-bit counter to `u64`.
pub fn u128_to_u64(v: u128) -> u64 {
    v.min(u64::MAX as u128) as u64
}

impl NvmeSmart {
    /// Parse a 512-byte SMART log page.
    pub fn parse(buf: &[u8]) -> Self {
        let kelvin = le16(buf, 1).unwrap_or(0);
        NvmeSmart {
            critical_warning: buf.first().copied().unwrap_or(0),
            temperature_c: if kelvin == 0 {
                None
            } else {
                Some(kelvin as f64 - 273.15)
            },
            available_spare: buf.get(3).copied().unwrap_or(0) as f64,
            available_spare_threshold: buf.get(4).copied().unwrap_or(0) as f64,
            percentage_used: buf.get(5).copied().unwrap_or(0) as f64,
            data_units_read: le128(buf, 32),
            data_units_written: le128(buf, 48),
            host_read_commands: le128(buf, 64),
            host_write_commands: le128(buf, 80),
            controller_busy_time: le128(buf, 96),
            power_cycles: le128(buf, 112),
            power_on_hours: le128(buf, 128),
            unsafe_shutdowns: le128(buf, 144),
            media_errors: le128(buf, 160),
            error_log_entries: le128(buf, 176),
        }
    }

    /// Lifetime bytes read. NVMe reports data units in thousands of
    /// 512-byte units.
    pub fn data_read_bytes(&self) -> u64 {
        u128_to_u64(
            self.data_units_read
                .saturating_mul(1000)
                .saturating_mul(512),
        )
    }

    /// Lifetime bytes written.
    pub fn data_written_bytes(&self) -> u64 {
        u128_to_u64(
            self.data_units_written
                .saturating_mul(1000)
                .saturating_mul(512),
        )
    }

    /// Health status derived from the critical warning bits.
    pub fn health(&self) -> &'static str {
        if self.critical_warning == 0 {
            "OK"
        } else {
            "WARNING"
        }
    }
}

/// Read the SMART log page from an NVMe controller/namespace node, read-only.
pub fn read_smart(device: &Path) -> io::Result<NvmeSmart> {
    let cpath = CString::new(device.as_os_str().as_encoded_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    // Aligned 512-byte buffer for the log page.
    let mut buffer = Box::new([0u64; 64]);
    let mut cmd = NvmeAdminCmd {
        opcode: NVME_ADMIN_GET_LOG_PAGE,
        nsid: 0xFFFF_FFFF,
        addr: buffer.as_mut_ptr() as u64,
        data_len: 512,
        // LID = 0x02, NUMD = 127 (128 dwords - 1).
        cdw10: NVME_LOG_SMART | (127 << 16),
        timeout_ms: 5_000,
        ..Default::default()
    };

    // SAFETY: open only reads; the ioctl is a read-only admin command with a
    // properly sized buffer and the documented command structure.
    unsafe {
        let fd = libc::open(cpath.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let rc = libc::ioctl(fd, NVME_IOCTL_ADMIN_CMD as _, &mut cmd);
        let err = io::Error::last_os_error();
        libc::close(fd);
        if rc != 0 {
            return Err(err);
        }
    }

    let mut bytes = [0u8; 512];
    for (i, chunk) in buffer.iter().enumerate() {
        bytes[i * 8..i * 8 + 8].copy_from_slice(&chunk.to_ne_bytes());
    }
    Ok(NvmeSmart::parse(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smart_fixture() -> Vec<u8> {
        let mut b = vec![0u8; 512];
        b[0] = 0; // no critical warning
        b[1..3].copy_from_slice(&(273 + 42u16).to_le_bytes()); // 42 °C
        b[3] = 100; // spare
        b[4] = 10; // spare threshold
        b[5] = 7; // 7% used
        b[32..48].copy_from_slice(&1234u128.to_le_bytes()); // read units
        b[48..64].copy_from_slice(&5678u128.to_le_bytes()); // written units
        b[112..128].copy_from_slice(&42u128.to_le_bytes()); // power cycles
        b[128..144].copy_from_slice(&12_345u128.to_le_bytes()); // power-on hours
        b[144..160].copy_from_slice(&3u128.to_le_bytes()); // unsafe shutdowns
        b[160..176].copy_from_slice(&2u128.to_le_bytes()); // media errors
        b[176..192].copy_from_slice(&9u128.to_le_bytes()); // error log entries
        b
    }

    #[test]
    fn parses_smart_log() {
        let s = NvmeSmart::parse(&smart_fixture());
        assert!((s.temperature_c.unwrap() - 42.0).abs() < 0.2);
        assert_eq!(s.percentage_used, 7.0);
        assert_eq!(s.power_on_hours, 12_345);
        assert_eq!(s.media_errors, 2);
        assert_eq!(s.data_read_bytes(), 1234 * 512_000);
        assert_eq!(s.health(), "OK");
    }

    #[test]
    fn short_buffer_does_not_panic() {
        let s = NvmeSmart::parse(&[1, 2, 3]);
        assert_eq!(s.critical_warning, 1);
        assert_eq!(s.power_on_hours, 0);
        // An empty buffer has no temperature sensor.
        assert_eq!(NvmeSmart::parse(&[]).temperature_c, None);
    }

    #[test]
    fn missing_device_is_an_error() {
        let err = read_smart(Path::new("/dev/definitely-not-a-nvme-device")).unwrap_err();
        assert!(matches!(
            err.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
        ));
    }
}
