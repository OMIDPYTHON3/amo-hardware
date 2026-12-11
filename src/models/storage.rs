//! Storage inventory and telemetry models (HDD, SATA SSD, NVMe, USB, eMMC).

use crate::models::ids::StorageKind;
use crate::models::metric::{Metric, Source};
use serde::{Deserialize, Serialize};

/// NVMe controller information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NvmeController {
    /// Controller name (`nvme0`).
    pub name: String,
    /// Model.
    pub model: Option<String>,
    /// Serial.
    pub serial: Option<String>,
    /// Firmware revision.
    pub firmware: Option<String>,
    /// Controller state.
    pub state: Option<String>,
    /// Transport (`pcie`, `tcp`, `rdma`, ...).
    pub transport: Option<String>,
    /// Transport address.
    pub address: Option<String>,
    /// Number of I/O queues.
    pub queue_count: Option<u64>,
    /// NUMA node.
    pub numa_node: Option<u64>,
    /// Subsystem NQN.
    pub subsysnqn: Option<String>,
}

/// SMART / health data, read-only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmartHealth {
    /// Overall availability of SMART data.
    pub available: bool,
    /// Health status (`PASSED`, `FAILED`, ...).
    pub health: Metric<String>,
    /// Temperature.
    pub temperature: Metric<f64>,
    /// Wear (percentage of endurance used).
    pub wear: Metric<f64>,
    /// Power-on hours.
    pub power_on_hours: Metric<u64>,
    /// Power cycles.
    pub power_cycles: Metric<u64>,
    /// Unsafe shutdowns.
    pub unsafe_shutdowns: Metric<u64>,
    /// Media errors.
    pub media_errors: Metric<u64>,
    /// Error log entries.
    pub error_log_entries: Metric<u64>,
    /// Bytes read (lifetime).
    pub data_read: Metric<u64>,
    /// Bytes written (lifetime).
    pub data_written: Metric<u64>,
    /// Available spare capacity (NVMe).
    pub available_spare: Metric<f64>,
    /// Critical warning bitmask (NVMe).
    pub critical_warning: Metric<u64>,
    /// Data source.
    pub source: Source,
}

impl SmartHealth {
    /// Empty SMART block with all metrics unsupported.
    pub fn empty() -> Self {
        let src = Source::derived("no SMART interface");
        SmartHealth {
            available: false,
            health: Metric::unsupported(crate::models::metric::Unit::State, src.clone()),
            temperature: Metric::unsupported(crate::models::metric::Unit::Celsius, src.clone()),
            wear: Metric::unsupported(crate::models::metric::Unit::Percent, src.clone()),
            power_on_hours: Metric::unsupported(crate::models::metric::Unit::Count, src.clone()),
            power_cycles: Metric::unsupported(crate::models::metric::Unit::Count, src.clone()),
            unsafe_shutdowns: Metric::unsupported(crate::models::metric::Unit::Count, src.clone()),
            media_errors: Metric::unsupported(crate::models::metric::Unit::Count, src.clone()),
            error_log_entries: Metric::unsupported(crate::models::metric::Unit::Count, src.clone()),
            data_read: Metric::unsupported(crate::models::metric::Unit::Bytes, src.clone()),
            data_written: Metric::unsupported(crate::models::metric::Unit::Bytes, src.clone()),
            available_spare: Metric::unsupported(crate::models::metric::Unit::Percent, src.clone()),
            critical_warning: Metric::unsupported(crate::models::metric::Unit::Count, src.clone()),
            source: src,
        }
    }
}

/// Static information about a block device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageDevice {
    /// Kernel name (`sda`, `nvme0n1`, `mmcblk0`).
    pub name: String,
    /// sysfs path.
    pub path: String,
    /// Device class.
    pub kind: StorageKind,
    /// Virtual device (loop, ram, zram, dm).
    pub virtual_device: bool,
    /// Removable media.
    pub removable: bool,
    /// Manufacturer.
    pub vendor: Option<String>,
    /// Model.
    pub model: Option<String>,
    /// Firmware revision.
    pub firmware: Option<String>,
    /// Serial number.
    pub serial: Option<String>,
    /// Capacity.
    pub capacity: Metric<u64>,
    /// Logical block size.
    pub logical_block_size: Option<u64>,
    /// Physical block size.
    pub physical_block_size: Option<u64>,
    /// Interface (`sata`, `nvme`, `usb`, `mmc`, `virtio`, ...).
    pub interface: Option<String>,
    /// Kernel driver.
    pub driver: Option<String>,
    /// NVMe controller details.
    pub nvme: Option<NvmeController>,
    /// Partitions.
    pub partitions: Vec<String>,
    /// Mount points backed by this device.
    pub mount_points: Vec<String>,
    /// SMART health.
    pub smart: SmartHealth,
}

/// Space usage of a mounted filesystem.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MountUsage {
    /// Backing device (`/dev/nvme0n1p2`, ...).
    pub device: Option<String>,
    /// Mount point.
    pub mount_point: String,
    /// Filesystem type.
    pub fs_type: String,
    /// Total bytes.
    pub total: Metric<u64>,
    /// Available bytes.
    pub available: Metric<u64>,
    /// Used bytes.
    pub used: Metric<u64>,
}

/// Storage inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageInventory {
    /// Block devices.
    pub devices: Vec<StorageDevice>,
    /// Mounted filesystems.
    pub mounts: Vec<MountUsage>,
}

/// Live storage telemetry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageTelemetry {
    /// Device name.
    pub name: String,
    /// Cumulative bytes read.
    pub read_bytes: Metric<u64>,
    /// Cumulative bytes written.
    pub write_bytes: Metric<u64>,
    /// Read IOPS (rate, when a previous sample exists).
    pub read_iops: Metric<f64>,
    /// Write IOPS.
    pub write_iops: Metric<f64>,
    /// Read throughput.
    pub read_throughput: Metric<f64>,
    /// Write throughput.
    pub write_throughput: Metric<f64>,
    /// Average read latency since boot (ms per request).
    pub read_latency: Metric<f64>,
    /// Average write latency since boot.
    pub write_latency: Metric<f64>,
    /// Device busy percentage during the sample window.
    pub utilization: Metric<f64>,
    /// Temperature.
    pub temperature: Metric<f64>,
    /// Wear.
    pub wear: Metric<f64>,
    /// Power-on hours.
    pub power_on_hours: Metric<u64>,
}
