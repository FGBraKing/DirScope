//! Directory nodes during a scan. Nodes are stored in creation order, so a parent always precedes its children.

use std::path::PathBuf;
use std::sync::Arc;

use super::TopFileCandidate;
use crate::domain::{DirOwn, DirTotals};
use crate::fs::InodeKey;

/// Direct statistics and parent-child relationships of a directory during a scan.
#[derive(Clone, Debug, Default)]
pub struct DirNode {
    /// Index of the parent node in the node array; `None` for the root.
    pub parent: Option<u32>,
    /// Directory name.
    pub name: String,
    /// Path relative to the monitored directory root, separated by `/`; the root is the empty string.
    pub path: String,
    /// Absolute directory path actually passed to `read_dir`, which may be a symlink target.
    pub(crate) actual_path: PathBuf,
    /// `(dev, ino)` of every ancestor including this directory, used for symlink loop detection.
    pub(crate) ancestors: Arc<Vec<InodeKey>>,
    /// Depth relative to the monitored directory root; the root is 0.
    pub depth: u32,
    /// Direct statistics.
    pub own: DirOwn,
    /// Totals. 4-2 fills these with direct values; 4-3 replaces them with bottom-up aggregation.
    pub totals: DirTotals,
    /// Flag bits.
    pub flags: u8,
    /// Bounded Top-N candidates for this directory.
    pub top_files: Vec<TopFileCandidate>,
}

#[cfg(test)]
mod tests {
    use super::DirNode;

    /// ADR-0025: cap the node so a field added without a memory-budget decision fails the build.
    /// The current 64-bit layout is 224 bytes; the ceiling leaves room for ABI padding.
    #[test]
    fn dir_node_stays_within_budget() {
        let size = std::mem::size_of::<DirNode>();
        assert!(
            size <= 240,
            "DirNode grew to {size} bytes; update ADR-0025 first"
        );
    }
}
