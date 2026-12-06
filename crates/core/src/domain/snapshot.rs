//! Directory statistics records, directory flag bits, and snapshot metadata.

use super::{ScanState, Timestamp, WatchId};

/// Direct statistics for a directory: only entries at its own level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirOwn {
    /// Sum of logical sizes of direct entries.
    pub logical_size: u64,
    /// Sum of allocated sizes of direct entries.
    pub allocated_size: u64,
    /// Number of direct files. A single directory cannot hold 2^32 entries in practice.
    pub direct_files: u32,
    /// Number of direct subdirectories.
    pub direct_dirs: u32,
    /// Number of direct symbolic links.
    pub symlinks: u32,
    /// Number of direct entries of other types.
    pub others: u32,
    /// Number of entries skipped by exclusion rules.
    pub excluded: u32,
    /// Number of inaccessible entries at this level.
    pub errors_here: u32,
}

/// Totals for a directory and all of its descendants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirTotals {
    /// Logical size total.
    pub logical_size: u64,
    /// Allocated size total.
    pub allocated_size: u64,
    /// Total number of files in the subtree.
    pub total_files: u32,
    /// Total number of directories, including itself.
    pub total_dirs: u32,
    /// Total number of inaccessible entries in the subtree.
    pub subtree_errors: u32,
}

impl DirTotals {
    /// Initializes totals from direct statistics.
    ///
    /// `total_dirs` starts at 0: the aggregation phase accumulates subdirectory counts from child nodes and adds 1 for the node itself.
    /// Using `direct_dirs` here would double-count every subdirectory once child nodes are added.
    pub fn from_own(own: DirOwn) -> Self {
        Self {
            logical_size: own.logical_size,
            allocated_size: own.allocated_size,
            total_files: own.direct_files,
            total_dirs: 0,
            subtree_errors: own.errors_here,
        }
    }
}

impl std::ops::AddAssign for DirTotals {
    fn add_assign(&mut self, other: Self) {
        self.logical_size = self.logical_size.saturating_add(other.logical_size);
        self.allocated_size = self.allocated_size.saturating_add(other.allocated_size);
        self.total_files = self.total_files.saturating_add(other.total_files);
        self.total_dirs = self.total_dirs.saturating_add(other.total_dirs);
        self.subtree_errors = self.subtree_errors.saturating_add(other.subtree_errors);
    }
}

/// One of the largest direct files in a directory (ADR-0020).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopFile {
    /// File name, relative to the directory that contains it.
    pub name: String,
    /// Allocated size in bytes, used for Top-N ranking.
    pub allocated_size: u64,
    /// Logical size in bytes, retained for display.
    pub logical_size: u64,
}

/// Flag bits for directory rows.
pub mod dir_flags {
    /// The directory itself is unreadable.
    pub const INACCESSIBLE: u8 = 1 << 0;
    /// This is a mount point and was skipped according to configuration.
    pub const MOUNT_SKIPPED: u8 = 1 << 1;
    /// Totals include data from a partial refresh and are estimates.
    pub const TOTALS_PARTIAL: u8 = 1 << 2;
}

/// Complete statistics for a directory after aggregation, corresponding to one row in the `dir_stats` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirRecord {
    /// Unique within a snapshot; the watched directory root is 0.
    pub dir_id: u64,
    /// Parent node's `dir_id`; `None` for the root.
    pub parent_id: Option<u64>,
    /// Directory name.
    pub name: String,
    /// Depth relative to the watched directory root; the root is 0.
    pub depth: u32,
    /// Path relative to the watched directory root; the root is the empty string.
    pub path: String,
    /// Direct statistics.
    pub own: DirOwn,
    /// Total statistics.
    pub totals: DirTotals,
    /// Flag bits, as the bitwise OR of values in `dir_flags`.
    pub flags: u8,
    /// Time when this directory was scanned.
    pub scanned_at: Timestamp,
    /// Largest direct files in this directory, ranked by allocated size.
    pub top_files: Vec<TopFile>,
}

/// Metadata for a committed snapshot, corresponding to one row in the `scans` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotMeta {
    /// Snapshot identifier.
    pub scan_id: i64,
    /// Watched directory it belongs to.
    pub watch_id: WatchId,
    /// `Complete` or `Incomplete`.
    pub status: ScanState,
    /// Scan start time.
    pub started_at: Timestamp,
    /// Scan end time.
    pub finished_at: Timestamp,
    /// Totals for the watched directory root.
    pub totals: DirTotals,
    /// Number of files that vanished during the scan.
    pub vanished: u64,
    /// Number of hard links skipped.
    pub hardlink_skipped: u64,
    /// Byte count of skipped hard links.
    pub hardlink_skipped_bytes: u64,
    /// Total number of errors.
    pub errors_total: u32,
    /// Summary of the effective scan configuration.
    pub config_digest: String,
    /// Number of subtree refreshes since the last full scan.
    pub partial_refresh_count: u32,
    /// Time of the most recent subtree refresh.
    pub last_partial_at: Option<Timestamp>,
}
