//! Guarded execution of optional external read-only tools.
//!
//! External utilities are a fallback, never the primary source. Execution is
//! restricted to an allow-list of tools, an allow-list of exact argument
//! shapes, a timeout, an output cap, a cleared environment and no shell. The
//! engine never constructs a command from untrusted strings.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Allow-listed external tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// `lspci` PCI listing fallback.
    Lspci,
    /// `iw` Wi-Fi information fallback.
    Iw,
    /// `smartctl` SMART fallback for ATA/SATA/USB drives.
    Smartctl,
    /// `nvme` NVMe information fallback.
    Nvme,
    /// `ethtool` link information fallback.
    Ethtool,
    /// `vcgencmd` Raspberry Pi firmware query.
    Vcgencmd,
}

impl Tool {
    /// Stable tool name.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Lspci => "lspci",
            Tool::Iw => "iw",
            Tool::Smartctl => "smartctl",
            Tool::Nvme => "nvme",
            Tool::Ethtool => "ethtool",
            Tool::Vcgencmd => "vcgencmd",
        }
    }

    /// Absolute candidate paths, in order.
    pub fn candidates(self) -> &'static [&'static str] {
        match self {
            Tool::Lspci => &[
                "/usr/bin/lspci",
                "/usr/sbin/lspci",
                "/bin/lspci",
                "/sbin/lspci",
            ],
            Tool::Iw => &["/usr/sbin/iw", "/usr/bin/iw", "/sbin/iw"],
            Tool::Smartctl => &["/usr/sbin/smartctl", "/usr/bin/smartctl", "/sbin/smartctl"],
            Tool::Nvme => &["/usr/sbin/nvme", "/usr/bin/nvme", "/sbin/nvme"],
            Tool::Ethtool => &["/usr/sbin/ethtool", "/usr/bin/ethtool", "/sbin/ethtool"],
            Tool::Vcgencmd => &["/usr/bin/vcgencmd", "/opt/vc/bin/vcgencmd"],
        }
    }

    /// Validate an argument vector against the allow-list.
    ///
    /// Only exact, read-only argument shapes are accepted. Interface and device
    /// names are restricted to a conservative character set.
    pub fn validate_args(self, args: &[&str]) -> bool {
        match self {
            Tool::Lspci => matches!(
                args,
                [] | ["-nn"] | ["-nnk"] | ["-Dnn"] | ["-Dnnk"] | ["-mmnn"]
            ),
            Tool::Iw => match args {
                ["dev"] => true,
                ["dev", iface, "link"] => safe_iface(iface),
                _ => false,
            },
            Tool::Smartctl => match args {
                [cmd, dev] if matches!(*cmd, "-a" | "-H" | "-i" | "-A" | "-j") => safe_dev(dev),
                ["-j", cmd, dev] if matches!(*cmd, "-a" | "-H" | "-i" | "-A") => safe_dev(dev),
                _ => false,
            },
            Tool::Nvme => match args {
                [cmd] if matches!(*cmd, "list") => true,
                [cmd, dev] if matches!(*cmd, "smart-log" | "id-ctrl" | "id-ns") => safe_dev(dev),
                _ => false,
            },
            Tool::Ethtool => match args {
                ["-i", iface] | ["-S", iface] | [iface] => safe_iface(iface),
                _ => false,
            },
            Tool::Vcgencmd => matches!(
                args,
                ["measure_temp"]
                    | ["get_throttled"]
                    | ["measure_volts"]
                    | ["measure_clock", "arm" | "core" | "v3d" | "h264"]
            ),
        }
    }
}

/// Conservative interface-name check.
fn safe_iface(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
}

/// Conservative device-node check (`/dev/...` only).
fn safe_dev(s: &str) -> bool {
    if !s.starts_with("/dev/") || s.len() > 64 {
        return false;
    }
    let rest = &s[5..];
    if !rest
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
    {
        return false;
    }
    // No traversal or empty components.
    rest.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Configuration for external tool execution.
#[derive(Debug, Clone)]
pub struct ExternalTools {
    enabled: bool,
    timeout: Duration,
    max_output: usize,
    search_paths: Vec<PathBuf>,
}

impl ExternalTools {
    /// Disabled (default): no external tool is ever executed.
    pub fn disabled() -> Self {
        ExternalTools {
            enabled: false,
            timeout: Duration::from_secs(5),
            max_output: 256 * 1024,
            search_paths: Vec::new(),
        }
    }

    /// Enabled with the default timeout.
    pub fn enabled() -> Self {
        ExternalTools {
            enabled: true,
            ..Self::disabled()
        }
    }

    /// Set the per-command timeout.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Set the output cap.
    pub fn with_max_output(mut self, max: usize) -> Self {
        self.max_output = max;
        self
    }

    /// Add extra search directories (mainly for tests and containers).
    pub fn with_search_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.search_paths.push(path.into());
        self
    }

    /// Whether execution is enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Locate an allow-listed tool.
    pub fn find(&self, tool: Tool) -> Option<PathBuf> {
        for dir in &self.search_paths {
            let p = dir.join(tool.name());
            if is_executable(&p) {
                return Some(p);
            }
        }
        tool.candidates()
            .iter()
            .map(PathBuf::from)
            .find(|p| is_executable(p))
    }

    /// Run an allow-listed tool with validated arguments.
    pub fn run(&self, tool: Tool, args: &[&str]) -> Result<String> {
        if !self.enabled {
            return Err(Error::ExternalCommandDenied {
                tool: tool.name().to_string(),
                reason: "external commands are disabled by policy".into(),
            });
        }
        if !tool.validate_args(args) {
            return Err(Error::ExternalCommandDenied {
                tool: tool.name().to_string(),
                reason: format!("arguments not in the allow-list: {args:?}"),
            });
        }
        let path = self
            .find(tool)
            .ok_or_else(|| Error::ExternalCommandDenied {
                tool: tool.name().to_string(),
                reason: "executable not found".into(),
            })?;
        let output = self.run_path(&path, args)?;
        Ok(output)
    }

    fn run_path(&self, path: &Path, args: &[&str]) -> Result<String> {
        let mut child = Command::new(path)
            .args(args)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::ExternalCommandFailed {
                tool: path.display().to_string(),
                reason: e.to_string(),
            })?;

        let deadline = Instant::now() + self.timeout;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(Error::ExternalCommandFailed {
                            tool: path.display().to_string(),
                            reason: format!("timed out after {:?}", self.timeout),
                        });
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => {
                    return Err(Error::ExternalCommandFailed {
                        tool: path.display().to_string(),
                        reason: e.to_string(),
                    })
                }
            }
        }

        let output = child
            .wait_with_output()
            .map_err(|e| Error::ExternalCommandFailed {
                tool: path.display().to_string(),
                reason: e.to_string(),
            })?;
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        if text.len() > self.max_output {
            text.truncate(self.max_output);
        }
        if text.is_empty() && !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(Error::ExternalCommandFailed {
                tool: path.display().to_string(),
                reason: format!("exit status {}: {}", output.status, stderr.trim()),
            });
        }
        Ok(text)
    }
}

impl Default for ExternalTools {
    fn default() -> Self {
        Self::disabled()
    }
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unlisted_arguments() {
        assert!(!Tool::Lspci.validate_args(&["-vvv"]));
        assert!(!Tool::Lspci.validate_args(&["; rm -rf /"]));
        assert!(Tool::Lspci.validate_args(&["-nnk"]));
        assert!(!Tool::Smartctl.validate_args(&["-a", "/etc/passwd"]));
        assert!(Tool::Smartctl.validate_args(&["-a", "/dev/sda"]));
        assert!(!Tool::Iw.validate_args(&["dev", "wlan0; reboot", "link"]));
        assert!(Tool::Iw.validate_args(&["dev", "wlan0", "link"]));
    }

    #[test]
    fn disabled_by_default() {
        let tools = ExternalTools::default();
        assert!(!tools.is_enabled());
        let err = tools.run(Tool::Lspci, &["-nn"]).unwrap_err();
        assert!(matches!(err, Error::ExternalCommandDenied { .. }));
    }

    #[test]
    fn no_shell_metacharacters_accepted() {
        for args in [vec!["-nn; id"], vec!["$(id)"], vec!["-nn", "|", "sh"]] {
            assert!(!Tool::Lspci.validate_args(&args));
        }
        assert!(!Tool::Ethtool.validate_args(&["-i", "eth0`id`"]));
    }

    #[test]
    fn path_safety() {
        assert!(safe_dev("/dev/nvme0n1"));
        assert!(!safe_dev("/dev/../etc/passwd"));
        assert!(!safe_dev("relative/path"));
        assert!(safe_iface("wlan0"));
        assert!(!safe_iface(""));
    }
}
