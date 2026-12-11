//! Read-only device-tree helpers for ARM platforms.
//!
//! The live tree is exposed at `/sys/firmware/devicetree/base` (and mirrored at
//! `/proc/device-tree`). Properties are raw bytes: strings are NUL terminated,
//! cells are big-endian u32.

use crate::fs::ReadOnlyRoot;
use crate::util::parsers::{be_u32, nul_strings};
use std::path::{Path, PathBuf};

/// A device-tree node discovered by a compatible-string search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DtNode {
    /// Node directory.
    pub path: PathBuf,
    /// Compatible strings.
    pub compatible: Vec<String>,
}

/// Bounded read-only view of the device tree.
pub struct Devicetree<'a> {
    fs: &'a ReadOnlyRoot,
    root: PathBuf,
}

impl<'a> Devicetree<'a> {
    /// Open the device tree, if the platform has one.
    pub fn new(fs: &'a ReadOnlyRoot) -> Self {
        let sys_root = fs.sys_path("firmware/devicetree/base");
        let root = if sys_root.exists() {
            sys_root
        } else {
            fs.proc_path("device-tree")
        };
        Devicetree { fs, root }
    }

    /// Whether a device tree exists.
    pub fn exists(&self) -> bool {
        self.root.is_dir()
    }

    /// Root directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// A string property.
    pub fn string(&self, rel: &str) -> Option<String> {
        let bytes = self.fs.read_bytes_opt(&self.root.join(rel))?;
        let s = String::from_utf8_lossy(&bytes)
            .trim_matches(|c: char| c == '\0' || c.is_whitespace())
            .to_string();
        (!s.is_empty()).then_some(s)
    }

    /// A string-list property.
    pub fn strings(&self, rel: &str) -> Vec<String> {
        self.fs
            .read_bytes_opt(&self.root.join(rel))
            .map(|b| nul_strings(&b))
            .unwrap_or_default()
    }

    /// A big-endian u32 property.
    pub fn u32(&self, rel: &str) -> Option<u32> {
        self.fs
            .read_bytes_opt(&self.root.join(rel))
            .and_then(|b| be_u32(&b))
    }

    /// All u32 cells of a property.
    pub fn u32s(&self, rel: &str) -> Vec<u32> {
        let Some(bytes) = self.fs.read_bytes_opt(&self.root.join(rel)) else {
            return Vec::new();
        };
        bytes.chunks_exact(4).filter_map(be_u32).collect()
    }

    /// Find nodes whose `compatible` property contains `needle`.
    ///
    /// The walk is bounded by depth and entry count so a pathological tree can
    /// never stall a scan.
    pub fn find_compatible(&self, needle: &str) -> Vec<DtNode> {
        let mut out = Vec::new();
        if !self.exists() {
            return out;
        }
        let mut queue = vec![(self.root.clone(), 0usize)];
        let mut visited = 0usize;
        while let Some((dir, depth)) = queue.pop() {
            if depth > 6 || visited > 4000 {
                break;
            }
            visited += 1;
            if let Some(bytes) = self.fs.read_bytes_opt(&dir.join("compatible")) {
                let compatible = nul_strings(&bytes);
                if compatible.iter().any(|c| c.contains(needle)) {
                    out.push(DtNode {
                        path: dir.clone(),
                        compatible,
                    });
                }
            }
            for entry in self.fs.read_dir_opt(&dir) {
                if entry.is_dir() {
                    queue.push((entry, depth + 1));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::AccessPolicy;
    use crate::fs::FsRoots;

    #[test]
    fn reads_mock_device_tree() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let dt = base.join("sys/firmware/devicetree/base");
        std::fs::create_dir_all(dt.join("gpu@7c000000")).unwrap();
        std::fs::write(dt.join("model"), b"Raspberry Pi 4 Model B\0").unwrap();
        std::fs::write(
            dt.join("compatible"),
            b"raspberrypi,4-model-b\0brcm,bcm2711\0",
        )
        .unwrap();
        std::fs::write(dt.join("gpu@7c000000/compatible"), b"brcm,2711-v3d\0").unwrap();
        std::fs::write(dt.join("gpu@7c000000/reg"), [0u8, 0, 0, 0, 0, 0x7c, 0, 0]).unwrap();

        let fs = ReadOnlyRoot::with_roots(FsRoots::under(base), AccessPolicy::elevated_read_only());
        let tree = Devicetree::new(&fs);
        assert!(tree.exists());
        assert_eq!(
            tree.string("model").as_deref(),
            Some("Raspberry Pi 4 Model B")
        );
        assert_eq!(tree.strings("compatible").len(), 2);
        let nodes = tree.find_compatible("v3d");
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].compatible, vec!["brcm,2711-v3d"]);
        assert_eq!(tree.u32("gpu@7c000000/reg"), Some(0));
    }

    #[test]
    fn absent_tree_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let fs = ReadOnlyRoot::with_roots(FsRoots::under(dir.path()), AccessPolicy::normal());
        let tree = Devicetree::new(&fs);
        assert!(!tree.exists());
        assert!(tree.find_compatible("mali").is_empty());
        assert_eq!(tree.string("model"), None);
    }
}
