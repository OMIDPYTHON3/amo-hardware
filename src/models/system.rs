//! System-level information: distribution, kernel, architecture, uptime,
//! virtualization and platform identification.

use crate::models::metric::{Metric, Unit};
use serde::{Deserialize, Serialize};

/// Static system information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemInfo {
    /// Distribution name (`NAME` from os-release).
    pub os_name: Option<String>,
    /// Distribution version (`VERSION_ID`).
    pub os_version: Option<String>,
    /// Distribution id (`ID`, e.g. `ubuntu`).
    pub os_id: Option<String>,
    /// Pretty distribution name.
    pub os_pretty_name: Option<String>,
    /// Kernel release (`/proc/sys/kernel/osrelease`).
    pub kernel_version: Option<String>,
    /// Kernel build string (`/proc/version`).
    pub kernel_build: Option<String>,
    /// Machine architecture (`aarch64`, `x86_64`, ...).
    pub architecture: String,
    /// Hostname.
    pub hostname: Option<String>,
    /// System vendor (DMI or device tree).
    pub system_vendor: Option<String>,
    /// System/board model.
    pub system_model: Option<String>,
    /// Device-tree model (ARM boards, e.g. `Raspberry Pi 4 Model B`).
    pub device_tree_model: Option<String>,
    /// Device-tree compatible strings (SoC identification).
    pub device_tree_compatible: Vec<String>,
    /// SoC name when identified.
    pub soc: Option<String>,
    /// True when the board is identified as a Raspberry Pi.
    pub raspberry_pi: Option<bool>,
    /// Uptime.
    pub uptime: Metric<f64>,
    /// Detected virtualization technology (`kvm`, `vmware`, `docker`, ...).
    pub virtualization: Option<String>,
    /// Hypervisor vendor/type when virtualized.
    pub hypervisor: Option<String>,
    /// Container runtime when running in a container.
    pub container: Option<String>,
    /// Kernel command line.
    pub kernel_cmdline: Option<String>,
    /// Boot id.
    pub boot_id: Option<String>,
    /// Kernel modules reported by `/proc/modules` (names only, best effort).
    pub kernel_modules: Vec<String>,
}

/// Classification of a kernel interface for capability reporting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status", content = "detail")]
pub enum InterfaceStatus {
    /// Readable.
    Available,
    /// Present but not permitted under the current access policy.
    PermissionDenied,
    /// Not present on this system.
    Absent,
    /// Present but returned an error.
    Error(String),
}

impl InterfaceStatus {
    /// True when the interface is readable.
    pub fn is_available(&self) -> bool {
        matches!(self, InterfaceStatus::Available)
    }
}

/// Telemetry for the system itself (boot/uptime/load).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemTelemetry {
    /// Seconds since boot.
    pub uptime: Metric<f64>,
    /// Idle seconds.
    pub idle: Metric<f64>,
    /// 1/5/15 minute load averages.
    pub load_average: Option<[f64; 3]>,
    /// Running / total tasks from `/proc/loadavg`.
    pub processes: Option<(u64, u64)>,
    /// Seconds spent booting (from `/proc/stat btime`).
    pub boot_time: Option<crate::util::time::Timestamp>,
}

impl SystemInfo {
    /// Architecture of the running system.
    pub fn current_architecture() -> String {
        std::env::consts::ARCH.to_string()
    }
}

/// Convenience unit for uptime metrics.
pub const UPTIME_UNIT: Unit = Unit::Seconds;
