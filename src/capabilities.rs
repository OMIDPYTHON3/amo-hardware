//! Capability discovery: which kernel interfaces, backends and external tools
//! are usable on this system.

use crate::access::AccessPolicy;
use crate::exec::{ExternalTools, Tool};
use crate::fs::ReadOnlyRoot;
use crate::models::system::InterfaceStatus;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Capability of one backend or collector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackendCapability {
    /// Backend id (`cpu.proc`, `gpu.nvml`, ...).
    pub id: String,
    /// Category.
    pub category: String,
    /// Status.
    pub status: InterfaceStatus,
    /// Whether it may need elevated read access.
    pub privileged: bool,
    /// Short description.
    pub description: String,
}

/// Capability of a GPU vendor backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuVendorCapability {
    /// Vendor (`nvidia`, `amd`, ...).
    pub vendor: String,
    /// Backends that can serve this vendor.
    pub backends: Vec<String>,
    /// Status.
    pub status: InterfaceStatus,
}

/// Capability of an external tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalToolCapability {
    /// Tool name.
    pub tool: String,
    /// Resolved path, when found.
    pub path: Option<String>,
    /// Status.
    pub status: InterfaceStatus,
}

/// Complete capability report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Kernel interface availability by dotted name.
    pub interfaces: BTreeMap<String, InterfaceStatus>,
    /// Collector / backend capabilities.
    pub backends: Vec<BackendCapability>,
    /// GPU vendor capabilities.
    pub gpu_vendors: Vec<GpuVendorCapability>,
    /// Running with effective uid 0.
    pub elevated: bool,
    /// Elevated read-only access enabled by policy.
    pub elevated_reads_allowed: bool,
    /// Effective access policy.
    pub access_policy: AccessPolicy,
    /// External tools.
    pub external_tools: Vec<ExternalToolCapability>,
}

impl Capabilities {
    /// Probe the system interfaces and tools.
    pub fn probe(fs: &ReadOnlyRoot, tools: &ExternalTools) -> Self {
        let mut interfaces = BTreeMap::new();
        for probe in INTERFACE_PROBES {
            let path = probe.resolve(fs);
            interfaces.insert(probe.name.to_string(), probe_path(fs, &path));
        }
        let external_tools = ALL_TOOLS
            .iter()
            .map(|tool| {
                let path = tools.find(*tool);
                ExternalToolCapability {
                    tool: tool.name().to_string(),
                    path: path.as_ref().map(|p| p.display().to_string()),
                    status: if path.is_some() {
                        InterfaceStatus::Available
                    } else {
                        InterfaceStatus::Absent
                    },
                }
            })
            .collect();
        Capabilities {
            interfaces,
            backends: Vec::new(),
            gpu_vendors: Vec::new(),
            elevated: fs.is_root(),
            elevated_reads_allowed: fs.access().allow_elevated_readonly,
            access_policy: fs.access(),
            external_tools,
        }
    }

    /// Status of a named interface (`Absent` when unknown).
    pub fn interface(&self, name: &str) -> InterfaceStatus {
        self.interfaces
            .get(name)
            .cloned()
            .unwrap_or(InterfaceStatus::Absent)
    }

    /// True when the named kernel interface is readable.
    pub fn has(&self, name: &str) -> bool {
        self.interface(name).is_available()
    }

    /// Add or replace a backend capability.
    pub fn push_backend(&mut self, cap: BackendCapability) {
        if let Some(existing) = self.backends.iter_mut().find(|b| b.id == cap.id) {
            *existing = cap;
        } else {
            self.backends.push(cap);
        }
    }
}

fn probe_path(fs: &ReadOnlyRoot, path: &Path) -> InterfaceStatus {
    // `Path::exists` hides permission errors as "not found"; use metadata so a
    // denied path is reported as denied.
    let meta = match fs.metadata(path) {
        Ok(meta) => meta,
        Err(e) => return status_from_io(&e),
    };
    if let Err(e) = fs.probe(path) {
        return status_from_io(&e);
    }
    if meta.is_dir() {
        match fs.read_dir(path) {
            Ok(_) => InterfaceStatus::Available,
            Err(e) => status_from_io(&e),
        }
    } else if meta.is_file() {
        match fs.read_string(path) {
            Ok(_) => InterfaceStatus::Available,
            Err(e) => status_from_io(&e),
        }
    } else {
        // Device node, socket or dangling symlink: readability is decided when
        // it is actually opened; report availability of the path itself.
        InterfaceStatus::Available
    }
}

fn status_from_io(e: &std::io::Error) -> InterfaceStatus {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => InterfaceStatus::PermissionDenied,
        std::io::ErrorKind::NotFound => InterfaceStatus::Absent,
        _ => InterfaceStatus::Error(e.to_string()),
    }
}

#[derive(Clone, Copy)]
enum Root {
    Proc,
    Sys,
    Etc,
    Dev,
    Usr,
}

impl Root {
    fn resolve(self, fs: &ReadOnlyRoot) -> PathBuf {
        match self {
            Root::Proc => fs.roots().proc.clone(),
            Root::Sys => fs.roots().sys.clone(),
            Root::Etc => fs.roots().etc.clone(),
            Root::Dev => fs.roots().dev.clone(),
            Root::Usr => PathBuf::from("/usr"),
        }
    }
}

struct InterfaceProbe {
    name: &'static str,
    root: Root,
    rel: &'static str,
}

impl InterfaceProbe {
    fn resolve(&self, fs: &ReadOnlyRoot) -> PathBuf {
        self.root.resolve(fs).join(self.rel)
    }
}

const INTERFACE_PROBES: &[InterfaceProbe] = &[
    InterfaceProbe {
        name: "proc.cpuinfo",
        root: Root::Proc,
        rel: "cpuinfo",
    },
    InterfaceProbe {
        name: "proc.stat",
        root: Root::Proc,
        rel: "stat",
    },
    InterfaceProbe {
        name: "proc.meminfo",
        root: Root::Proc,
        rel: "meminfo",
    },
    InterfaceProbe {
        name: "proc.mounts",
        root: Root::Proc,
        rel: "mounts",
    },
    InterfaceProbe {
        name: "proc.uptime",
        root: Root::Proc,
        rel: "uptime",
    },
    InterfaceProbe {
        name: "proc.loadavg",
        root: Root::Proc,
        rel: "loadavg",
    },
    InterfaceProbe {
        name: "proc.diskstats",
        root: Root::Proc,
        rel: "diskstats",
    },
    InterfaceProbe {
        name: "proc.net.dev",
        root: Root::Proc,
        rel: "net/dev",
    },
    InterfaceProbe {
        name: "proc.net.wireless",
        root: Root::Proc,
        rel: "net/wireless",
    },
    InterfaceProbe {
        name: "proc.swaps",
        root: Root::Proc,
        rel: "swaps",
    },
    InterfaceProbe {
        name: "proc.modules",
        root: Root::Proc,
        rel: "modules",
    },
    InterfaceProbe {
        name: "proc.cmdline",
        root: Root::Proc,
        rel: "cmdline",
    },
    InterfaceProbe {
        name: "proc.device_tree",
        root: Root::Proc,
        rel: "device-tree",
    },
    InterfaceProbe {
        name: "sys.cpu",
        root: Root::Sys,
        rel: "devices/system/cpu",
    },
    InterfaceProbe {
        name: "sys.numa",
        root: Root::Sys,
        rel: "devices/system/node",
    },
    InterfaceProbe {
        name: "sys.hwmon",
        root: Root::Sys,
        rel: "class/hwmon",
    },
    InterfaceProbe {
        name: "sys.thermal",
        root: Root::Sys,
        rel: "class/thermal",
    },
    InterfaceProbe {
        name: "sys.powercap",
        root: Root::Sys,
        rel: "class/powercap",
    },
    InterfaceProbe {
        name: "sys.power_supply",
        root: Root::Sys,
        rel: "class/power_supply",
    },
    InterfaceProbe {
        name: "sys.drm",
        root: Root::Sys,
        rel: "class/drm",
    },
    InterfaceProbe {
        name: "sys.net",
        root: Root::Sys,
        rel: "class/net",
    },
    InterfaceProbe {
        name: "sys.pci",
        root: Root::Sys,
        rel: "bus/pci/devices",
    },
    InterfaceProbe {
        name: "sys.usb",
        root: Root::Sys,
        rel: "bus/usb/devices",
    },
    InterfaceProbe {
        name: "sys.bluetooth",
        root: Root::Sys,
        rel: "class/bluetooth",
    },
    InterfaceProbe {
        name: "sys.nvme",
        root: Root::Sys,
        rel: "class/nvme",
    },
    InterfaceProbe {
        name: "sys.block",
        root: Root::Sys,
        rel: "block",
    },
    InterfaceProbe {
        name: "sys.devfreq",
        root: Root::Sys,
        rel: "class/devfreq",
    },
    InterfaceProbe {
        name: "sys.kfd",
        root: Root::Sys,
        rel: "class/kfd",
    },
    InterfaceProbe {
        name: "sys.kgsl",
        root: Root::Sys,
        rel: "class/kgsl",
    },
    InterfaceProbe {
        name: "sys.dmi.id",
        root: Root::Sys,
        rel: "class/dmi/id",
    },
    InterfaceProbe {
        name: "sys.dmi.tables",
        root: Root::Sys,
        rel: "firmware/dmi/tables",
    },
    InterfaceProbe {
        name: "sys.devicetree",
        root: Root::Sys,
        rel: "firmware/devicetree/base",
    },
    InterfaceProbe {
        name: "sys.hypervisor",
        root: Root::Sys,
        rel: "hypervisor",
    },
    InterfaceProbe {
        name: "etc.os_release",
        root: Root::Etc,
        rel: "os-release",
    },
    InterfaceProbe {
        name: "dev.nvme0",
        root: Root::Dev,
        rel: "nvme0",
    },
    InterfaceProbe {
        name: "names.pci_ids",
        root: Root::Usr,
        rel: "share/misc/pci.ids",
    },
    InterfaceProbe {
        name: "names.usb_ids",
        root: Root::Usr,
        rel: "share/misc/usb.ids",
    },
];

const ALL_TOOLS: &[Tool] = &[
    Tool::Lspci,
    Tool::Iw,
    Tool::Smartctl,
    Tool::Nvme,
    Tool::Ethtool,
    Tool::Vcgencmd,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::AccessPolicy;

    #[test]
    fn probes_real_system_without_panicking() {
        let fs = ReadOnlyRoot::new(AccessPolicy::normal());
        let caps = Capabilities::probe(&fs, &ExternalTools::disabled());
        assert!(caps.has("proc.cpuinfo"));
        assert_eq!(caps.interfaces.len(), INTERFACE_PROBES.len());
        // Every probe must yield a status, never a panic.
        for status in caps.interfaces.values() {
            assert!(matches!(
                status,
                InterfaceStatus::Available
                    | InterfaceStatus::PermissionDenied
                    | InterfaceStatus::Absent
                    | InterfaceStatus::Error(_)
            ));
        }
    }
}
