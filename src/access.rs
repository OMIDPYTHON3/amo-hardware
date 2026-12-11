//! Access policy: what the engine is allowed to read.
//!
//! The policy only ever governs *reads*. There is no configuration that
//! enables writes, because the read-only filesystem layer has no write API.

use serde::{Deserialize, Serialize};

/// Read access policy for a scan.
///
/// The default policy is "normal user mode": world-readable kernel interfaces
/// only, no external commands, no network probes. An application may opt into
/// elevated read-only access, but the engine never escalates privileges by
/// itself (no `setuid`, no `sudo`, no capability changes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessPolicy {
    /// Allow reading root-only files when the process happens to be running as
    /// root. When false, files without a world-read bit are reported as
    /// `permission_denied` even for root, keeping normal-mode semantics.
    pub allow_elevated_readonly: bool,
    /// Allow a small allow-list of read-only external tools as fallback
    /// providers (`lspci`, `iw`, `smartctl`, ...). Disabled by default.
    pub allow_external_commands: bool,
    /// Allow opening block device nodes read-only for SMART log pages.
    pub allow_device_io: bool,
    /// Allow the optional TCP latency / loss probe (network traffic only, no
    /// hardware or system modification).
    pub allow_network_probe: bool,
}

impl AccessPolicy {
    /// Normal user mode: no elevated reads, no external tools, no probes.
    pub fn normal() -> Self {
        AccessPolicy {
            allow_elevated_readonly: false,
            allow_external_commands: false,
            allow_device_io: true,
            allow_network_probe: false,
        }
    }

    /// Elevated read-only mode: root-only kernel files may be read when the
    /// process has the privileges. Still strictly read-only.
    pub fn elevated_read_only() -> Self {
        AccessPolicy {
            allow_elevated_readonly: true,
            ..Self::normal()
        }
    }

    /// Enable the allow-listed external tools.
    pub fn with_external_commands(mut self, allow: bool) -> Self {
        self.allow_external_commands = allow;
        self
    }

    /// Enable or disable read-only block device ioctls.
    pub fn with_device_io(mut self, allow: bool) -> Self {
        self.allow_device_io = allow;
        self
    }

    /// Enable or disable the TCP latency probe.
    pub fn with_network_probe(mut self, allow: bool) -> Self {
        self.allow_network_probe = allow;
        self
    }
}

impl Default for AccessPolicy {
    fn default() -> Self {
        Self::normal()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_conservative() {
        let p = AccessPolicy::default();
        assert!(!p.allow_elevated_readonly);
        assert!(!p.allow_external_commands);
        assert!(!p.allow_network_probe);
    }

    #[test]
    fn elevated_only_changes_reads() {
        let p = AccessPolicy::elevated_read_only();
        assert!(p.allow_elevated_readonly);
        assert!(!p.allow_external_commands);
    }
}
