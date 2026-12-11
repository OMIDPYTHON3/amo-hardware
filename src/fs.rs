//! Read-only filesystem layer.
//!
//! Every collector accesses `/proc`, `/sys`, `/etc` and `/dev` through
//! [`ReadOnlyRoot`]. The type intentionally exposes only read operations: there
//! is no method that can create, modify or delete a file. Root paths are
//! configurable so the whole engine can run against a mocked filesystem tree in
//! tests.

use crate::access::AccessPolicy;
use crate::syscall;
use std::io;
use std::path::{Path, PathBuf};

/// Filesystem roots used by the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsRoots {
    /// procfs root (default `/proc`).
    pub proc: PathBuf,
    /// sysfs root (default `/sys`).
    pub sys: PathBuf,
    /// devtmpfs root (default `/dev`).
    pub dev: PathBuf,
    /// System configuration root (default `/etc`).
    pub etc: PathBuf,
    /// Runtime state root (default `/run`).
    pub run: PathBuf,
}

impl FsRoots {
    /// Real system roots.
    pub fn system() -> Self {
        FsRoots {
            proc: PathBuf::from("/proc"),
            sys: PathBuf::from("/sys"),
            dev: PathBuf::from("/dev"),
            etc: PathBuf::from("/etc"),
            run: PathBuf::from("/run"),
        }
    }

    /// True when these are the real system roots.
    pub fn is_system(&self) -> bool {
        self.proc == *"/proc" && self.sys == *"/sys"
    }

    /// Mock roots below a single base directory laid out as
    /// `base/proc`, `base/sys`, `base/dev`, `base/etc`, `base/run`.
    pub fn under(base: impl Into<PathBuf>) -> Self {
        let base = base.into();
        FsRoots {
            proc: base.join("proc"),
            sys: base.join("sys"),
            dev: base.join("dev"),
            etc: base.join("etc"),
            run: base.join("run"),
        }
    }
}

impl Default for FsRoots {
    fn default() -> Self {
        Self::system()
    }
}

/// Read-only view over the kernel interfaces.
#[derive(Debug, Clone)]
pub struct ReadOnlyRoot {
    roots: FsRoots,
    access: AccessPolicy,
}

impl ReadOnlyRoot {
    /// Root on the real system with the given access policy.
    pub fn new(access: AccessPolicy) -> Self {
        ReadOnlyRoot {
            roots: FsRoots::system(),
            access,
        }
    }

    /// Root with explicit filesystem roots (used by tests and containers).
    pub fn with_roots(roots: FsRoots, access: AccessPolicy) -> Self {
        ReadOnlyRoot { roots, access }
    }

    /// The configured roots.
    pub fn roots(&self) -> &FsRoots {
        &self.roots
    }

    /// The access policy.
    pub fn access(&self) -> AccessPolicy {
        self.access
    }

    /// Path below the procfs root.
    pub fn proc_path(&self, rel: impl AsRef<Path>) -> PathBuf {
        self.roots.proc.join(rel)
    }

    /// Path below the sysfs root.
    pub fn sys_path(&self, rel: impl AsRef<Path>) -> PathBuf {
        self.roots.sys.join(rel)
    }

    /// Path below the dev root.
    pub fn dev_path(&self, rel: impl AsRef<Path>) -> PathBuf {
        self.roots.dev.join(rel)
    }

    /// Path below the etc root.
    pub fn etc_path(&self, rel: impl AsRef<Path>) -> PathBuf {
        self.roots.etc.join(rel)
    }

    /// Path below the run root.
    pub fn run_path(&self, rel: impl AsRef<Path>) -> PathBuf {
        self.roots.run.join(rel)
    }

    /// True when the process runs with effective uid 0.
    pub fn is_root(&self) -> bool {
        syscall::effective_uid() == 0
    }

    /// True when privileged reads are enabled by policy.
    pub fn elevated_reads(&self) -> bool {
        self.access.allow_elevated_readonly
    }

    /// Enforce the access policy for a read.
    ///
    /// Normal mode means "world-readable kernel interfaces", regardless of
    /// the uid: a root-only file is reported as permission denied even for
    /// root (or for its owner) unless elevated read-only access is enabled.
    /// This keeps the policy deterministic and prevents silently using
    /// privileges.
    fn check_read(&self, path: &Path) -> io::Result<()> {
        if self.access.allow_elevated_readonly {
            return Ok(());
        }
        let meta = std::fs::metadata(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = meta.permissions().mode();
            let allowed = if meta.is_dir() {
                mode & 0o001 != 0 || mode & 0o004 != 0
            } else {
                mode & 0o004 != 0
            };
            if !allowed {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
        }
        Ok(())
    }

    /// Read a text file.
    pub fn read_string(&self, path: &Path) -> io::Result<String> {
        self.check_read(path)?;
        std::fs::read_to_string(path)
    }

    /// Read a text file, returning `None` on any error (optional probe).
    pub fn read_string_opt(&self, path: &Path) -> Option<String> {
        self.read_string(path).ok()
    }

    /// Read raw bytes (EDID, SMBIOS tables, device tree properties).
    pub fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.check_read(path)?;
        std::fs::read(path)
    }

    /// Read raw bytes, returning `None` on any error.
    pub fn read_bytes_opt(&self, path: &Path) -> Option<Vec<u8>> {
        self.read_bytes(path).ok()
    }

    /// Trimmed text content, or `None`.
    pub fn read_trimmed(&self, path: &Path) -> Option<String> {
        self.read_string_opt(path).map(|s| s.trim().to_string())
    }

    /// Parse a `u64` from a file.
    pub fn read_u64(&self, path: &Path) -> Option<u64> {
        self.read_string_opt(path)
            .and_then(|s| crate::util::parsers::parse_u64(&s))
    }

    /// Parse an `f64` from a file.
    pub fn read_f64(&self, path: &Path) -> Option<f64> {
        self.read_string_opt(path)
            .and_then(|s| crate::util::parsers::parse_f64(&s))
    }

    /// Directory entries (unsorted, as returned by the kernel).
    pub fn read_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        self.check_read(path)?;
        let mut out = Vec::new();
        for entry in std::fs::read_dir(path)? {
            out.push(entry?.path());
        }
        Ok(out)
    }

    /// Directory entries sorted by name, or an empty vector.
    pub fn read_dir_opt(&self, path: &Path) -> Vec<PathBuf> {
        let mut v = self.read_dir(path).unwrap_or_default();
        v.sort();
        v
    }

    /// Entries of a directory whose file name matches a predicate.
    pub fn read_dir_filtered(&self, path: &Path, pred: impl Fn(&str) -> bool) -> Vec<PathBuf> {
        self.read_dir_opt(path)
            .into_iter()
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(&pred))
            .collect()
    }

    /// Path exists.
    pub fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    /// Path is a directory.
    pub fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    /// Path is a regular file.
    pub fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    /// Metadata for a path.
    pub fn metadata(&self, path: &Path) -> io::Result<std::fs::Metadata> {
        std::fs::metadata(path)
    }

    /// Symlink target.
    pub fn read_link(&self, path: &Path) -> io::Result<PathBuf> {
        std::fs::read_link(path)
    }

    /// Name of the driver bound to a device directory (`device/driver`).
    pub fn driver_name(&self, device: &Path) -> Option<String> {
        self.read_link(&device.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
    }

    /// Name of a symlink's target.
    pub fn link_target_name(&self, path: &Path) -> Option<String> {
        self.read_link(path)
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
    }

    /// Resolve a symlink to an absolute, normalized path.
    ///
    /// Canonicalization is read-only; if it fails (dangling or restricted
    /// link) the un-normalized join is returned instead.
    pub fn resolve_link(&self, path: &Path) -> Option<PathBuf> {
        let target = self.read_link(path).ok()?;
        let joined = if target.is_absolute() {
            target
        } else {
            path.parent()?.join(target)
        };
        Some(std::fs::canonicalize(&joined).unwrap_or(joined))
    }

    /// Check whether a file/directory can be read under the current policy.
    pub fn probe(&self, path: &Path) -> io::Result<()> {
        self.check_read(path)
    }

    /// Filesystem space statistics for a mount point (read-only syscall).
    pub fn statvfs(&self, path: &Path) -> io::Result<syscall::FsStats> {
        syscall::statvfs(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_roots_layout() {
        let roots = FsRoots::under("/tmp/example");
        assert_eq!(roots.proc, PathBuf::from("/tmp/example/proc"));
        assert_eq!(roots.sys, PathBuf::from("/tmp/example/sys"));
    }

    #[test]
    fn real_proc_is_readable() {
        let root = ReadOnlyRoot::new(AccessPolicy::normal());
        let cpuinfo = root.read_string(&root.proc_path("cpuinfo"));
        assert!(cpuinfo.is_ok());
    }
}
