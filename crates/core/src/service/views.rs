//! View models: the display layer reads only these structures and does not derive status or estimate markers itself.

use crate::accounting::estimate::Estimate;
use crate::accounting::overview::{Delta, DeltaUnavailable, OverviewAggregate};
use crate::domain::{
    DirRecord, EntryErrorKind, ErrorEntry, ProgressSnapshot, ScanState, SnapshotMeta, Timestamp,
    TopFile, Watch, WatchId, WatchStatus,
};

/// Sort key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    /// Size descending.
    #[default]
    SizeDesc,
    /// Size ascending.
    SizeAsc,
    /// Name ascending.
    NameAsc,
    /// Name descending.
    NameDesc,
    /// File count descending.
    FilesDesc,
    /// File count ascending.
    FilesAsc,
}

impl SortKey {
    /// Human-readable label for menus and help, instead of the `Debug` variant name.
    pub fn label(self) -> &'static str {
        match self {
            Self::SizeDesc => "size ↓",
            Self::SizeAsc => "size ↑",
            Self::NameAsc => "name ↑",
            Self::NameDesc => "name ↓",
            Self::FilesDesc => "files ↓",
            Self::FilesAsc => "files ↑",
        }
    }
}

/// A row in the overview.
#[derive(Clone, Debug)]
pub struct WatchView {
    /// Watched entry.
    pub watch: Watch,
    /// Derived display status.
    pub status: WatchStatus,
    /// Totals from the current snapshot.
    pub totals: Option<crate::domain::DirTotals>,
    /// Scan finish time of the current snapshot.
    pub scanned_at: Option<Timestamp>,
    /// Change since the previous snapshot.
    pub delta: Result<Delta, DeltaUnavailable>,
    /// Estimate marker.
    pub estimated: Estimate,
    /// Watched directories that contain this one.
    pub covered_by: Vec<WatchId>,
    /// Total error count.
    pub errors_total: u32,
    /// Progress while a scan is running.
    pub progress: Option<ProgressSnapshot>,
}

/// Overview view model.
#[derive(Clone, Debug)]
pub struct OverviewModel {
    /// Watched directory rows, ordered by the sort key.
    pub watches: Vec<WatchView>,
    /// Aggregate totals and overlap information.
    pub aggregate: OverviewAggregate,
}

/// A child directory row in the browser.
#[derive(Clone, Debug)]
pub struct ChildRow {
    /// Directory row.
    pub record: DirRecord,
    /// Share of the parent directory's total, or `None` when the denominator is zero.
    pub percent: Option<f32>,
    /// Whether the total is an estimate.
    pub estimated: bool,
}

/// Directory browser view model.
#[derive(Clone, Debug)]
pub struct DirViewModel {
    /// Owning watched entry.
    pub watch: Watch,
    /// Current path.
    pub path: String,
    /// Current directory row.
    pub dir: DirRecord,
    /// Direct child directory rows.
    pub children: Vec<ChildRow>,
    /// Bytes occupied directly by this directory.
    pub own_bytes: u64,
    /// Share of the parent directory's total represented by direct usage.
    pub own_percent: Option<f32>,
    /// Current snapshot metadata.
    pub snapshot: SnapshotMeta,
    /// Whether the snapshot is stale.
    pub stale: bool,
    /// Largest direct files in the current directory.
    pub top_files: Vec<TopFile>,
}

/// Watched directory details.
#[derive(Clone, Debug)]
pub struct WatchDetails {
    /// Watched entry.
    pub watch: Watch,
    /// Derived display status.
    pub status: WatchStatus,
    /// Current snapshot.
    pub current: Option<SnapshotMeta>,
    /// Previous snapshot.
    pub previous: Option<SnapshotMeta>,
    /// Retained snapshots, newest first, for the details trend (ADR-0021).
    pub history: Vec<SnapshotMeta>,
    /// Directory whose Top-N files are listed.
    pub top_files_path: String,
    /// Largest direct files in `top_files_path`.
    pub top_files: Vec<TopFile>,
}

/// One page of the error list.
#[derive(Clone, Debug)]
pub struct ErrorPage {
    /// Details on this page.
    pub entries: Vec<ErrorEntry>,
    /// Total error count.
    pub total: u32,
    /// Counts by kind.
    pub by_kind: Vec<(EntryErrorKind, u32)>,
}

/// A report for one watched directory.
#[derive(Clone, Debug)]
pub struct WatchReport {
    /// Watched entry.
    pub watch: Watch,
    /// Current snapshot.
    pub snapshot: Option<SnapshotMeta>,
    /// Directory rows truncated by depth.
    pub dirs: Vec<DirRecord>,
}

/// Report view model.
#[derive(Clone, Debug)]
pub struct Report {
    /// Generation time.
    pub generated_at: Timestamp,
    /// Reports for each watched directory.
    pub watches: Vec<WatchReport>,
}

/// Summary of one scan result.
#[derive(Clone, Debug)]
pub struct CommitSummary {
    /// Snapshot ID.
    pub scan_id: i64,
    /// Watched directory.
    pub watch_id: WatchId,
    /// Scan status.
    pub status: ScanState,
    /// Scan scope.
    pub scope: crate::domain::ScanScope,
    /// Root totals.
    pub totals: crate::domain::DirTotals,
    /// Total error count.
    pub errors_total: u32,
    /// Scan duration.
    pub duration: std::time::Duration,
}
