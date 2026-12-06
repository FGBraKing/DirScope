//! Directory records produced by a scan, plus the scratch state needed only during traversal.
//!
//! The node array is created directly as `Vec<DirRecord>` so there is no end-of-scan conversion
//! with two full arrays alive at once (ADR-0025). Traversal-only fields live in [`ScanScratch`],
//! which is dropped as soon as `walk` returns.

use std::path::PathBuf;
use std::sync::Arc;

use super::TopFileCandidate;
use crate::domain::{DirRecord, Timestamp};
use crate::fs::InodeKey;

/// Build one record in creation order; `dir_id` and `scanned_at` are sealed after traversal.
pub(crate) fn child_record(
    parent: Option<u32>,
    depth: u32,
    name: String,
    path: String,
    mount_skipped: bool,
) -> DirRecord {
    DirRecord {
        dir_id: 0,
        parent_id: parent.map(|parent| parent as u64),
        name,
        depth,
        path,
        own: Default::default(),
        totals: Default::default(),
        flags: if mount_skipped {
            crate::domain::dir_flags::MOUNT_SKIPPED
        } else {
            0
        },
        scanned_at: Timestamp::UNIX_EPOCH,
        top_files: Vec::new(),
    }
}

/// Traversal-only state indexed by node position. Dropped before the outcome is assembled.
#[derive(Default)]
pub(crate) struct ScanScratch {
    /// Real path used for `read_dir`; differs from `root.join(path)` only for followed symlinks.
    pub(crate) actual_paths: Vec<PathBuf>,
    /// Ancestor stacks for symlink loop detection; empty when symlink following is off.
    pub(crate) ancestors: Vec<Arc<Vec<InodeKey>>>,
    /// Bounded Top-N candidates pending global inode deduplication; moved into `DirRecord.top_files` at finalize.
    pub(crate) top_candidates: Vec<Vec<TopFileCandidate>>,
}

/// Fill `dir_id` and `scanned_at` in place once all nodes exist.
pub(crate) fn seal_records(nodes: &mut [DirRecord], scanned_at: Timestamp) {
    for (index, node) in nodes.iter_mut().enumerate() {
        node.dir_id = index as u64;
        node.scanned_at = scanned_at;
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::DirRecord;

    /// ADR-0025: cap the in-scan record so a field added without a memory-budget decision fails.
    #[test]
    fn dir_record_stays_within_budget() {
        let size = std::mem::size_of::<DirRecord>();
        assert!(
            size <= 240,
            "DirRecord grew to {size} bytes; update ADR-0025 first"
        );
    }
}
