//! Minimal libc wrappers.
//!
//! All `unsafe` in the crate is confined to this module (plus the NVMe ioctl
//! module). Each wrapper is a thin, documented read-only libc call.

use std::ffi::CString;
use std::io;
use std::path::Path;

/// Effective user id.
pub fn effective_uid() -> u32 {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// Filesystem space statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsStats {
    /// Total bytes.
    pub total: u64,
    /// Free bytes (including reserved).
    pub free: u64,
    /// Free bytes available to unprivileged users.
    pub available: u64,
    /// Total inodes.
    pub files: u64,
    /// Free inodes.
    pub files_free: u64,
    /// Block size used for the byte counts.
    pub block_size: u64,
}

/// `statvfs(2)` wrapper.
pub fn statvfs(path: &Path) -> io::Result<FsStats> {
    let cpath = CString::new(path.as_os_str().as_encoded_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    // SAFETY: `statvfs` is initialized by libc; `cpath` is a valid NUL-terminated
    // string for the duration of the call, which only reads metadata.
    unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(cpath.as_ptr(), &mut stat) != 0 {
            return Err(io::Error::last_os_error());
        }
        let block_size = stat.f_frsize as u64;
        Ok(FsStats {
            total: stat.f_blocks as u64 * block_size,
            free: stat.f_bfree as u64 * block_size,
            available: stat.f_bavail as u64 * block_size,
            files: stat.f_files as u64,
            files_free: stat.f_ffree as u64,
            block_size,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statvfs_root_works() {
        let stats = statvfs(Path::new("/")).expect("statvfs /");
        assert!(stats.total > 0);
        assert!(stats.available <= stats.total);
    }

    #[test]
    fn statvfs_missing_path_fails() {
        assert!(statvfs(Path::new("/definitely/not/here")).is_err());
    }
}
