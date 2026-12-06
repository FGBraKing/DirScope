//! Directory records produced by a scan, plus the scratch state needed only during traversal.
//!
//! The node array is created directly as `Vec<DirRecord>` so there is no end-of-scan conversion
//! with two full arrays alive at once (ADR-0025). Top-N candidates live in [`ScanScratch`], which
//! is dropped as soon as `walk` returns; paths and ancestor stacks travel with the traversal queue.

use super::TopFileCandidate;
use crate::domain::{DirRecord, Timestamp};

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
///
/// Real paths and ancestor stacks live in the traversal queue so they are released as soon
/// as a directory is visited instead of being retained for the whole scan (ADR-0025).
#[derive(Default)]
pub(crate) struct ScanScratch {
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
    use super::{ScanScratch, TopFileCandidate};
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

    /// ADR-0025: traversal paths and ancestor stacks belong to the queue, not to a node-indexed side table.
    #[test]
    fn scratch_holds_only_top_candidates() {
        assert_eq!(
            std::mem::size_of::<ScanScratch>(),
            std::mem::size_of::<Vec<Vec<TopFileCandidate>>>()
        );
    }
}
