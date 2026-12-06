//! Read operations: snapshots, status, directory rows, and error entries.

use rusqlite::{Connection, OptionalExtension, params};

use crate::domain::{
    DirOwn, DirRecord, DirTotals, EntryErrorKind, ErrorEntry, ScanState, SnapshotMeta, Timestamp,
    TopFile, WatchId,
};

use super::super::{StorageError, WatchStatusRecord};
use super::queries::{error_kind_from_str, status_from_str};

/// Read a count written as SQLite INTEGER, saturating legacy values above `u32::MAX` instead of
/// failing the whole snapshot (ADR-0025: counts were narrowed to u32 in 2026-12-06).
fn saturating_count(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn load_scan_meta(
    connection: &Connection,
    scan_id: i64,
) -> Result<SnapshotMeta, StorageError> {
    let (
        watch_id,
        status,
        started_at,
        finished_at,
        logical_size,
        allocated_size,
        total_files,
        total_dirs,
        subtree_errors,
        vanished,
        hardlink_skipped,
        hardlink_skipped_bytes,
        errors_total,
        config_digest,
        partial_refresh_count,
        last_partial_at,
    ): (
        String,
        String,
        String,
        String,
        u64,
        u64,
        i64,
        i64,
        i64,
        u64,
        u64,
        u64,
        u32,
        String,
        u32,
        Option<String>,
    ) = connection.query_row(
        "SELECT watch_id, status, started_at, finished_at, logical_size, allocated_size,
                total_files, total_dirs, subtree_errors, vanished, hardlink_skipped,
                hardlink_skipped_bytes, errors_total, config_digest, partial_refresh_count,
                last_partial_at
         FROM scans WHERE scan_id = ?1",
        params![scan_id],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
                row.get(9)?,
                row.get(10)?,
                row.get(11)?,
                row.get(12)?,
                row.get(13)?,
                row.get(14)?,
                row.get(15)?,
            ))
        },
    )?;
    let parse = |text: String| {
        text.parse::<Timestamp>()
            .map_err(|_| StorageError::Corrupt("bad timestamp in scans".to_owned()))
    };
    Ok(SnapshotMeta {
        scan_id,
        watch_id: WatchId::from_hex(&watch_id).map_err(StorageError::Corrupt)?,
        status: status_from_str(&status),
        started_at: parse(started_at)?,
        finished_at: parse(finished_at)?,
        totals: DirTotals {
            logical_size,
            allocated_size,
            total_files: saturating_count(total_files),
            total_dirs: saturating_count(total_dirs),
            subtree_errors: saturating_count(subtree_errors),
        },
        vanished,
        hardlink_skipped,
        hardlink_skipped_bytes,
        errors_total,
        config_digest,
        partial_refresh_count,
        last_partial_at: last_partial_at.map(parse).transpose()?,
    })
}

pub(crate) fn snapshots(
    connection: &Connection,
    watch_id: &WatchId,
) -> Result<Option<(SnapshotMeta, Option<SnapshotMeta>)>, StorageError> {
    let (current, previous): (Option<i64>, Option<i64>) = connection
        .query_row(
            "SELECT current_scan_id, previous_scan_id FROM watch_state WHERE watch_id = ?1",
            params![watch_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .unwrap_or((None, None));
    let Some(current) = current else {
        return Ok(None);
    };
    let current_meta = load_scan_meta(connection, current)?;
    let previous_meta = previous
        .map(|id| load_scan_meta(connection, id))
        .transpose()?;
    Ok(Some((current_meta, previous_meta)))
}

/// Snapshots of one watch, newest first (ADR-0021).
pub(crate) fn snapshot_history(
    connection: &Connection,
    watch_id: &WatchId,
    limit: u32,
) -> Result<Vec<SnapshotMeta>, StorageError> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = {
        let mut statement = connection.prepare(
            "SELECT scan_id FROM scans WHERE watch_id = ?1 ORDER BY scan_id DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(params![watch_id.as_str(), limit], |row| row.get(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    ids.into_iter()
        .map(|id| load_scan_meta(connection, id))
        .collect()
}

pub(crate) fn watch_status(
    connection: &Connection,
    watch_id: &WatchId,
) -> Result<WatchStatusRecord, StorageError> {
    let (current, previous, status, at, message): (
        Option<i64>,
        Option<i64>,
        String,
        Option<String>,
        Option<String>,
    ) = connection
        .query_row(
            "SELECT current_scan_id, previous_scan_id, last_attempt_status,
                    last_attempt_at, last_attempt_message
             FROM watch_state WHERE watch_id = ?1",
            params![watch_id.as_str()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?
        .unwrap_or((None, None, "complete".to_owned(), None, None));
    let last_attempt_status = match status.as_str() {
        "failed" => Some(ScanState::Failed),
        "cancelled" => Some(ScanState::Cancelled),
        _ => None,
    };
    Ok(WatchStatusRecord {
        current_scan_id: current,
        previous_scan_id: previous,
        last_attempt_status,
        last_attempt_at: at
            .map(|text| {
                text.parse::<Timestamp>()
                    .map_err(|_| StorageError::Corrupt("bad last_attempt_at".to_owned()))
            })
            .transpose()?,
        last_attempt_message: message,
    })
}

#[derive(Debug, thiserror::Error)]
#[error("bad timestamp in dir_stats")]
struct BadTimestamp;

/// Convert corruption markers in row decoding errors to `Corrupt`, leaving all others as driver errors.
fn map_dir_error(error: rusqlite::Error) -> StorageError {
    if let rusqlite::Error::FromSqlConversionFailure(_, _, source) = &error
        && source.downcast_ref::<BadTimestamp>().is_some()
    {
        return StorageError::Corrupt(error.to_string());
    }
    StorageError::Sqlite(error)
}

fn dir_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DirRecord> {
    let scanned_at: String = row.get(19)?;
    Ok(DirRecord {
        dir_id: row.get(0)?,
        parent_id: row.get(1)?,
        name: row.get(2)?,
        depth: row.get(3)?,
        path: row.get(4)?,
        own: DirOwn {
            logical_size: row.get(5)?,
            allocated_size: row.get(6)?,
            direct_files: saturating_count(row.get(7)?),
            direct_dirs: saturating_count(row.get(8)?),
            symlinks: saturating_count(row.get(9)?),
            others: saturating_count(row.get(10)?),
            excluded: saturating_count(row.get(11)?),
            errors_here: saturating_count(row.get(12)?),
        },
        totals: DirTotals {
            logical_size: row.get(13)?,
            allocated_size: row.get(14)?,
            total_files: saturating_count(row.get(15)?),
            total_dirs: saturating_count(row.get(16)?),
            subtree_errors: saturating_count(row.get(17)?),
        },
        flags: row.get(18)?,
        scanned_at: scanned_at.parse().map_err(|_| {
            rusqlite::Error::FromSqlConversionFailure(
                19,
                rusqlite::types::Type::Text,
                Box::new(BadTimestamp),
            )
        })?,
        top_files: Vec::new(),
    })
}

const DIR_COLUMNS: &str = "dir_id, parent_id, name, depth, path,
    own_logical_size, own_allocated_size, direct_files, direct_dirs, symlinks,
    others, excluded, errors_here, logical_size, allocated_size, total_files,
    total_dirs, subtree_errors, flags, scanned_at";

pub(crate) fn dir(
    connection: &Connection,
    scan_id: i64,
    path: &str,
) -> Result<Option<DirRecord>, StorageError> {
    let sql = format!("SELECT {DIR_COLUMNS} FROM dir_stats WHERE scan_id = ?1 AND path = ?2");
    connection
        .query_row(&sql, params![scan_id, path], dir_from_row)
        .optional()
        .map_err(map_dir_error)
}

pub(crate) fn children(
    connection: &Connection,
    scan_id: i64,
    parent_id: u64,
) -> Result<Vec<DirRecord>, StorageError> {
    let sql = format!("SELECT {DIR_COLUMNS} FROM dir_stats WHERE scan_id = ?1 AND parent_id = ?2");
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map(params![scan_id, parent_id], dir_from_row)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(map_dir_error)
}

pub(crate) fn errors(
    connection: &Connection,
    scan_id: i64,
    offset: u32,
    limit: u32,
) -> Result<Vec<ErrorEntry>, StorageError> {
    let mut statement = connection.prepare(
        "SELECT path, kind, message FROM scan_errors
         WHERE scan_id = ?1 ORDER BY seq LIMIT ?2 OFFSET ?3",
    )?;
    let rows = statement.query_map(params![scan_id, limit, offset], |row| {
        let kind: String = row.get(1)?;
        Ok(ErrorEntry {
            path: row.get(0)?,
            kind: error_kind_from_str(&kind),
            message: row.get(2)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(StorageError::from)
}

pub(crate) fn error_counts(
    connection: &Connection,
    scan_id: i64,
) -> Result<Vec<(EntryErrorKind, u32)>, StorageError> {
    let mut statement = connection
        .prepare("SELECT kind, COUNT(*) FROM scan_errors WHERE scan_id = ?1 GROUP BY kind")?;
    let rows = statement.query_map(params![scan_id], |row| {
        let kind: String = row.get(0)?;
        Ok((error_kind_from_str(&kind), row.get(1)?))
    })?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(StorageError::from)
}

pub(crate) fn directories_up_to_depth(
    connection: &Connection,
    scan_id: i64,
    max_depth: u32,
) -> Result<Vec<DirRecord>, StorageError> {
    let sql = format!(
        "SELECT {DIR_COLUMNS} FROM dir_stats WHERE scan_id = ?1 AND depth <= ?2 ORDER BY path"
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map(params![scan_id, max_depth], dir_from_row)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(map_dir_error)
}

pub(crate) fn top_files(
    connection: &Connection,
    scan_id: i64,
    dir_id: u64,
    limit: usize,
) -> Result<Vec<TopFile>, StorageError> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let mut statement = connection.prepare(
        "SELECT name, allocated_size, logical_size FROM top_files
         WHERE scan_id = ?1 AND dir_id = ?2 ORDER BY seq LIMIT ?3",
    )?;
    let rows = statement.query_map(params![scan_id, dir_id, limit as u64], |row| {
        Ok(TopFile {
            name: row.get(0)?,
            allocated_size: row.get(1)?,
            logical_size: row.get(2)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(StorageError::from)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use rusqlite::Connection;

    use super::{load_scan_meta, saturating_count};
    use crate::domain::WatchId;

    #[test]
    fn oversized_counts_saturate_instead_of_failing_readback() {
        assert_eq!(saturating_count(7), 7);
        assert_eq!(saturating_count(i64::MAX), u32::MAX);
        assert_eq!(saturating_count(-1), u32::MAX);

        let connection = Connection::open_in_memory().expect("in-memory database");
        connection
            .execute_batch(
                "CREATE TABLE scans (
                    scan_id INTEGER PRIMARY KEY, watch_id TEXT NOT NULL, status TEXT NOT NULL,
                    started_at TEXT NOT NULL, finished_at TEXT NOT NULL,
                    logical_size INTEGER NOT NULL, allocated_size INTEGER NOT NULL,
                    total_files INTEGER NOT NULL, total_dirs INTEGER NOT NULL,
                    subtree_errors INTEGER NOT NULL, vanished INTEGER NOT NULL,
                    hardlink_skipped INTEGER NOT NULL, hardlink_skipped_bytes INTEGER NOT NULL,
                    errors_total INTEGER NOT NULL, config_digest TEXT NOT NULL,
                    partial_refresh_count INTEGER NOT NULL DEFAULT 0, last_partial_at TEXT
                 );",
            )
            .expect("create scans table");
        let when = crate::domain::Timestamp::UNIX_EPOCH.to_string();
        connection
            .execute(
                "INSERT INTO scans (scan_id, watch_id, status, started_at, finished_at,
                    logical_size, allocated_size, total_files, total_dirs, subtree_errors,
                    vanished, hardlink_skipped, hardlink_skipped_bytes, errors_total, config_digest)
                 VALUES (1, ?1, 'complete', ?2, ?2, 0, 0, ?3, ?3, ?3, 0, 0, 0, 0, '')",
                rusqlite::params![WatchId::new().to_string(), when, i64::MAX,],
            )
            .expect("insert oversized counts");

        let meta = load_scan_meta(&connection, 1).expect("oversized counts must not fail readback");
        assert_eq!(meta.totals.total_files, u32::MAX);
        assert_eq!(meta.totals.total_dirs, u32::MAX);
        assert_eq!(meta.totals.subtree_errors, u32::MAX);
    }
}
