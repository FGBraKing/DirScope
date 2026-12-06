//! Persistence layer: snapshot storage, switching, retention policy, subtree refresh, and recovery.
//!
//! It only manages the SQLite file in the data directory; it neither accesses watched directories nor contains business rules.

pub(crate) mod sqlite;
#[cfg(test)]
mod tests;

use crate::domain::{
    DirRecord, EntryErrorKind, ErrorEntry, ScanOutcome, ScanState, SnapshotMeta, Timestamp,
    TopFile, WatchId,
};

/// Direct mapping of a row in the `watch_state` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchStatusRecord {
    /// Current snapshot ID.
    pub current_scan_id: Option<i64>,
    /// Previous snapshot ID.
    pub previous_scan_id: Option<i64>,
    /// Status of the most recent failed or cancelled attempt.
    pub last_attempt_status: Option<ScanState>,
    /// Time of the most recent attempt.
    pub last_attempt_at: Option<Timestamp>,
    /// Reason for the most recent attempt.
    pub last_attempt_message: Option<String>,
}

/// Persistence errors.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// Failed to open or migrate the database.
    #[error("cannot open or migrate the database: {0}")]
    Open(String),
    /// Database file is corrupt.
    #[error("database file is corrupt: {0}")]
    Corrupt(String),
    /// Database was created by a newer version of the program.
    #[error("database was created by a newer version of DirScope")]
    SchemaTooNew,
    /// No migration script is available.
    #[error("database schema cannot be migrated")]
    CannotMigrate,
    /// Database is locked.
    #[error("database is busy")]
    Busy,
    /// Requested data does not exist.
    #[error("requested data was not found")]
    NotFound,
    /// SQLite driver error.
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    /// File I/O error.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Consistent read contract. A `ReadStore` handle is either a single read call or an open
/// read transaction; all reads through one handle observe the same SQLite snapshot.
pub trait ReadStore {
    /// Read the current and previous snapshots.
    fn snapshots(
        &self,
        watch_id: &WatchId,
    ) -> Result<Option<(SnapshotMeta, Option<SnapshotMeta>)>, StorageError>;

    /// Read at most `limit` snapshots for a watch, newest first (ADR-0021).
    fn snapshot_history(
        &self,
        watch_id: &WatchId,
        limit: u32,
    ) -> Result<Vec<SnapshotMeta>, StorageError>;

    /// Read the status record for a watched directory.
    fn watch_status(&self, watch_id: &WatchId) -> Result<WatchStatusRecord, StorageError>;

    /// Read one directory row by path.
    fn dir(&self, scan_id: i64, path: &str) -> Result<Option<DirRecord>, StorageError>;

    /// Read the direct children of a directory.
    fn children(&self, scan_id: i64, parent_id: u64) -> Result<Vec<DirRecord>, StorageError>;

    /// Read error entries with pagination.
    fn errors(
        &self,
        scan_id: i64,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<ErrorEntry>, StorageError>;

    /// Count errors for an entire snapshot by category, independent of pagination.
    fn error_counts(&self, scan_id: i64) -> Result<Vec<(EntryErrorKind, u32)>, StorageError>;

    /// Read directory rows with depth no greater than `max_depth`.
    fn directories_up_to_depth(
        &self,
        scan_id: i64,
        max_depth: u32,
    ) -> Result<Vec<DirRecord>, StorageError>;

    /// Read the largest direct files of one directory, at most `limit` rows.
    fn top_files(
        &self,
        scan_id: i64,
        dir_id: u64,
        limit: usize,
    ) -> Result<Vec<TopFile>, StorageError>;
}

/// Persistence layer contract.
pub trait Store: ReadStore + Send + Sync {
    /// Commit a full scan, switch the current and previous snapshots, and keep at most `retain` snapshots in one transaction.
    fn commit_full_scan(
        &self,
        watch_id: &WatchId,
        outcome: &ScanOutcome,
        retain: u32,
    ) -> Result<SnapshotMeta, StorageError>;

    /// Replace a subtree and recompute totals along the ancestor chain in one transaction.
    fn apply_subtree_refresh(
        &self,
        watch_id: &WatchId,
        outcome: &ScanOutcome,
    ) -> Result<SnapshotMeta, StorageError>;

    /// Record the most recent failed or cancelled attempt. The time is provided by the caller via the injected clock.
    fn record_attempt(
        &self,
        watch_id: &WatchId,
        status: ScanState,
        message: Option<&str>,
        at: Timestamp,
    ) -> Result<(), StorageError>;

    /// Delete all scan data for a watched directory.
    fn delete_watch_data(&self, watch_id: &WatchId) -> Result<(), StorageError>;

    /// Reconcile: delete scan data for watched directories missing from the list, returning the number of scans deleted.
    fn delete_scans_not_in(&self, watch_ids: &[WatchId]) -> Result<u64, StorageError>;

    /// Clear all business tables.
    fn reset(&self) -> Result<(), StorageError>;

    /// Run the whole-file integrity check on demand, independent of opening the store.
    fn integrity_check(&self) -> Result<(), StorageError>;

    /// Open a read transaction so that every read through the returned handle sees one snapshot.
    /// The handle holds the read connection for its lifetime; callers must not keep it across a
    /// scan commit they expect to observe. Dropping the handle rolls the transaction back.
    fn read_tx(&self) -> Result<Box<dyn ReadStore + '_>, StorageError>;
}
