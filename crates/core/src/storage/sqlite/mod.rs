//! SQLite persistence implementation: one connection each for reads and writes, WAL mode, and all writes in a single transaction.

pub(crate) mod migrate;
pub(crate) mod queries;
pub(crate) mod queries_maintenance;
pub(crate) mod queries_read;
pub(crate) mod schema;

use std::io::Read;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

use super::{
    DirRecord, EntryErrorKind, ErrorEntry, ReadStore, ScanOutcome, ScanState, SnapshotMeta,
    StorageError, Store, Timestamp, TopFile, WatchId, WatchStatusRecord,
};
use crate::domain::Clock;

/// SQLite storage.
pub struct SqliteStore {
    read: Mutex<Connection>,
    write: Mutex<Connection>,
}

impl SqliteStore {
    /// Open a database, run migrations, and perform a quick integrity check.
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        Self::open_inner(path, true)
    }

    /// Open a database without the whole-file integrity check, so a UI can draw its first frame
    /// before verification. The header, schema, and migrations are still validated.
    pub fn open_deferred_check(path: &Path) -> Result<Self, StorageError> {
        Self::open_inner(path, false)
    }

    fn open_inner(path: &Path, check: bool) -> Result<Self, StorageError> {
        // SQLite treats non-database files as empty databases, so check the file header first. Read only 16 bytes,
        // to avoid loading the whole database into memory (the main source of peak startup memory on large databases).
        let mut header = [0u8; 16];
        let read = std::fs::File::open(path)
            .and_then(|mut file| file.read(&mut header))
            .unwrap_or(0);
        if read > 0 && !header.starts_with(b"SQLite format 3\0") {
            return Err(StorageError::Corrupt("bad database header".to_owned()));
        }
        let mut read = Connection::open(path)?;
        configure(&read)?;
        // Force reading the schema: a non-database file will report "file is not a database" at this step.
        let _: i64 = read
            .query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))
            .map_err(classify_schema_error)?;
        migrate::migrate(&mut read)?;
        if check {
            queries::quick_check(&read)?;
        }

        let write = Connection::open(path)?;
        configure(&write)?;
        Ok(Self {
            read: Mutex::new(read),
            write: Mutex::new(write),
        })
    }
}

/// Only "the file is not a database" means corruption. Busy, locked, and cannot-open errors
/// must stay in their own categories so `--recover-cache` cannot rename a healthy database.
pub(crate) fn classify_schema_error(error: rusqlite::Error) -> StorageError {
    match error {
        rusqlite::Error::SqliteFailure(ref failure, _)
            if matches!(
                failure.code,
                rusqlite::ErrorCode::DatabaseBusy
                    | rusqlite::ErrorCode::DatabaseLocked
                    | rusqlite::ErrorCode::CannotOpen
            ) =>
        {
            StorageError::Sqlite(error)
        }
        other => StorageError::Corrupt(other.to_string()),
    }
}

fn configure(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

/// Rename a corrupt database file to preserve it instead of deleting it. The timestamp is provided by the caller via the injected clock.
pub fn recover_corrupt_database(
    data_dir: &Path,
    clock: &dyn Clock,
) -> Result<std::path::PathBuf, StorageError> {
    recover_corrupt_database_with(data_dir, clock, |from, to| {
        std::fs::rename(from, to)?;
        Ok(())
    })
}

/// Recover with an injectable rename operation, so failure rollbacks can be tested deterministically.
pub(crate) fn recover_corrupt_database_with<F>(
    data_dir: &Path,
    clock: &dyn Clock,
    rename: F,
) -> Result<std::path::PathBuf, StorageError>
where
    F: Fn(&Path, &Path) -> Result<(), std::io::Error>,
{
    let original = data_dir.join("dirscope.db");
    let stamp = clock.now().as_nanoseconds();
    let renamed = data_dir.join(format!("dirscope.db.corrupt-{stamp}"));
    let mut moved: Vec<(std::path::PathBuf, std::path::PathBuf)> = Vec::new();
    let result = (|| -> Result<(), StorageError> {
        // Move sidecars first and the main database last: if any step fails, the main database is
        // still at its original path and every successful rename can be undone.
        for suffix in ["-wal", "-shm"] {
            let mut from = original.file_name().unwrap_or_default().to_os_string();
            from.push(suffix);
            let source = original.with_file_name(from);
            if source.exists() {
                let mut to = renamed.file_name().unwrap_or_default().to_os_string();
                to.push(suffix);
                let target = renamed.with_file_name(to);
                rename(&source, &target)?;
                moved.push((source, target));
            }
        }
        rename(&original, &renamed)?;
        moved.push((original.clone(), renamed.clone()));
        Ok(())
    })();
    if let Err(error) = result {
        for (source, target) in moved.into_iter().rev() {
            let _ = std::fs::rename(&target, &source);
        }
        return Err(error);
    }
    Ok(renamed)
}

impl Store for SqliteStore {
    fn integrity_check(&self) -> Result<(), StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        queries::quick_check(&read)
    }

    fn commit_full_scan(
        &self,
        watch_id: &WatchId,
        outcome: &ScanOutcome,
        retain: u32,
    ) -> Result<SnapshotMeta, StorageError> {
        let mut write = self.write.lock().unwrap_or_else(|e| e.into_inner());
        queries::commit_full_scan(&mut write, watch_id, outcome, retain)
    }

    fn apply_subtree_refresh(
        &self,
        watch_id: &WatchId,
        outcome: &ScanOutcome,
    ) -> Result<SnapshotMeta, StorageError> {
        let mut write = self.write.lock().unwrap_or_else(|e| e.into_inner());
        queries::apply_subtree_refresh(&mut write, watch_id, outcome)
    }

    fn record_attempt(
        &self,
        watch_id: &WatchId,
        status: ScanState,
        message: Option<&str>,
        at: Timestamp,
    ) -> Result<(), StorageError> {
        let mut write = self.write.lock().unwrap_or_else(|e| e.into_inner());
        queries_maintenance::record_attempt(&mut write, watch_id, status, message, at)
    }

    fn delete_watch_data(&self, watch_id: &WatchId) -> Result<(), StorageError> {
        let mut write = self.write.lock().unwrap_or_else(|e| e.into_inner());
        queries_maintenance::delete_watch_data(&mut write, watch_id)
    }

    fn delete_scans_not_in(&self, watch_ids: &[WatchId]) -> Result<u64, StorageError> {
        let mut write = self.write.lock().unwrap_or_else(|e| e.into_inner());
        queries_maintenance::delete_scans_not_in(&mut write, watch_ids)
    }

    fn reset(&self) -> Result<(), StorageError> {
        let mut write = self.write.lock().unwrap_or_else(|e| e.into_inner());
        queries_maintenance::reset(&mut write)
    }

    fn read_tx(&self) -> Result<Box<dyn ReadStore + '_>, StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        Ok(Box::new(SqliteReadTx::begin(read)?))
    }
}

/// One read transaction: holds the read connection and starts an explicit deferred transaction.
/// SQLite takes the snapshot on the first read; every later read through this handle sees it.
struct SqliteReadTx<'a> {
    conn: MutexGuard<'a, Connection>,
}

impl<'a> SqliteReadTx<'a> {
    fn begin(conn: MutexGuard<'a, Connection>) -> Result<Self, StorageError> {
        conn.execute_batch("BEGIN DEFERRED")?;
        Ok(Self { conn })
    }
}

impl Drop for SqliteReadTx<'_> {
    fn drop(&mut self) {
        let _ = self.conn.execute_batch("ROLLBACK");
    }
}

/// A single read call uses no explicit transaction and just locks the connection per call.
impl ReadStore for SqliteStore {
    fn snapshots(
        &self,
        watch_id: &WatchId,
    ) -> Result<Option<(SnapshotMeta, Option<SnapshotMeta>)>, StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        queries_read::snapshots(&read, watch_id)
    }

    fn watch_status(&self, watch_id: &WatchId) -> Result<WatchStatusRecord, StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        queries_read::watch_status(&read, watch_id)
    }

    fn snapshot_history(
        &self,
        watch_id: &WatchId,
        limit: u32,
    ) -> Result<Vec<SnapshotMeta>, StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        queries_read::snapshot_history(&read, watch_id, limit)
    }

    fn dir(&self, scan_id: i64, path: &str) -> Result<Option<DirRecord>, StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        queries_read::dir(&read, scan_id, path)
    }

    fn children(&self, scan_id: i64, parent_id: u64) -> Result<Vec<DirRecord>, StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        queries_read::children(&read, scan_id, parent_id)
    }

    fn errors(
        &self,
        scan_id: i64,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<ErrorEntry>, StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        queries_read::errors(&read, scan_id, offset, limit)
    }

    fn error_counts(&self, scan_id: i64) -> Result<Vec<(EntryErrorKind, u32)>, StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        queries_read::error_counts(&read, scan_id)
    }

    fn directories_up_to_depth(
        &self,
        scan_id: i64,
        max_depth: u32,
    ) -> Result<Vec<DirRecord>, StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        queries_read::directories_up_to_depth(&read, scan_id, max_depth)
    }

    fn top_files(
        &self,
        scan_id: i64,
        dir_id: u64,
        limit: usize,
    ) -> Result<Vec<TopFile>, StorageError> {
        let read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        queries_read::top_files(&read, scan_id, dir_id, limit)
    }
}

/// The transaction handle forwards each read to the same connection inside the open transaction.
impl ReadStore for SqliteReadTx<'_> {
    fn snapshots(
        &self,
        watch_id: &WatchId,
    ) -> Result<Option<(SnapshotMeta, Option<SnapshotMeta>)>, StorageError> {
        queries_read::snapshots(&self.conn, watch_id)
    }

    fn watch_status(&self, watch_id: &WatchId) -> Result<WatchStatusRecord, StorageError> {
        queries_read::watch_status(&self.conn, watch_id)
    }

    fn snapshot_history(
        &self,
        watch_id: &WatchId,
        limit: u32,
    ) -> Result<Vec<SnapshotMeta>, StorageError> {
        queries_read::snapshot_history(&self.conn, watch_id, limit)
    }

    fn dir(&self, scan_id: i64, path: &str) -> Result<Option<DirRecord>, StorageError> {
        queries_read::dir(&self.conn, scan_id, path)
    }

    fn children(&self, scan_id: i64, parent_id: u64) -> Result<Vec<DirRecord>, StorageError> {
        queries_read::children(&self.conn, scan_id, parent_id)
    }

    fn errors(
        &self,
        scan_id: i64,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<ErrorEntry>, StorageError> {
        queries_read::errors(&self.conn, scan_id, offset, limit)
    }

    fn error_counts(&self, scan_id: i64) -> Result<Vec<(EntryErrorKind, u32)>, StorageError> {
        queries_read::error_counts(&self.conn, scan_id)
    }

    fn directories_up_to_depth(
        &self,
        scan_id: i64,
        max_depth: u32,
    ) -> Result<Vec<DirRecord>, StorageError> {
        queries_read::directories_up_to_depth(&self.conn, scan_id, max_depth)
    }

    fn top_files(
        &self,
        scan_id: i64,
        dir_id: u64,
        limit: usize,
    ) -> Result<Vec<TopFile>, StorageError> {
        queries_read::top_files(&self.conn, scan_id, dir_id, limit)
    }
}
