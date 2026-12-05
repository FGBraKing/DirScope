//! Derived states displayed in the UI.

use super::{ScanState, SnapshotMeta, Timestamp};

/// Display state derived from the coordinator state, path accessibility, and snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayStatus {
    /// Queued.
    Queued,
    /// Scanning.
    Running,
    /// The path is currently inaccessible.
    Missing,
    /// Never scanned.
    NeverScanned,
    /// Snapshot is stale.
    Stale,
    /// Last scan was incomplete.
    Incomplete,
    /// Last scan was complete.
    Complete,
}

/// Record of the most recent failed or cancelled attempt.
#[derive(Clone, Debug)]
pub struct AttemptRecord {
    /// `Failed` or `Cancelled`.
    pub status: ScanState,
    /// Time of the attempt.
    pub at: Timestamp,
    /// Failure reason.
    pub message: Option<String>,
}

/// Current display state of a watched directory.
#[derive(Clone, Debug)]
pub struct WatchStatus {
    /// Derived display state.
    pub display: DisplayStatus,
    /// Most recent failure or cancellation, if any.
    pub last_attempt: Option<AttemptRecord>,
    /// Snapshot currently used for display, if any.
    pub data_from: Option<SnapshotMeta>,
}
