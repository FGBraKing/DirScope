//! Scan states, scan scopes, scan outcomes, and progress snapshots.

use std::path::PathBuf;

use super::{DirRecord, ErrorList, Timestamp};

/// Scan state of a watched directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanState {
    /// Never scanned.
    NeverScanned,
    /// Queued and waiting to be scanned.
    Queued,
    /// Scanning.
    Running,
    /// Scan completed fully.
    Complete,
    /// Scan completed with entry-level errors.
    Incomplete,
    /// Scan failed.
    Failed,
    /// Scan cancelled.
    Cancelled,
}

/// Scope of a scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanScope {
    /// The entire watched directory.
    Full,
    /// A subtree under the watched directory; `path` is relative to the watched directory root and must not be empty.
    Subtree { path: String },
}

/// Complete outcome of a scan.
#[derive(Clone, Debug)]
pub struct ScanOutcome {
    /// Scan scope.
    pub scope: ScanScope,
    /// Only `Complete` or `Incomplete`.
    pub status: ScanState,
    /// Scan start time.
    pub started_at: Timestamp,
    /// Scan end time.
    pub finished_at: Timestamp,
    /// The root of the scan scope comes first and has `dir_id` 0; the remaining entries are in creation order.
    pub dirs: Vec<DirRecord>,
    /// Entry-level errors.
    pub errors: ErrorList,
    /// Number of files that vanished during the scan; not counted as errors.
    pub vanished: u64,
    /// Number of hard links skipped.
    pub hardlink_skipped: u64,
    /// Logical byte count of skipped hard links.
    pub hardlink_skipped_bytes: u64,
    /// True when the platform does not provide allocated block counts; in that case allocated size equals logical size.
    pub allocated_is_estimate: bool,
    /// Summary of the effective scan configuration.
    pub config_digest: String,
}

/// Read-only snapshot of progress.
#[derive(Clone, Debug)]
pub struct ProgressSnapshot {
    /// Number of entries processed.
    pub entries: u64,
    /// Number of bytes processed.
    pub bytes: u64,
    /// Number of errors encountered.
    pub errors: u64,
    /// Scan start time.
    pub started_at: Timestamp,
    /// Path currently being processed.
    pub current_path: PathBuf,
    /// Estimated completion ratio, present only when a previous snapshot is available.
    pub estimate: Option<f32>,
}
