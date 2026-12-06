//! SQL implementation for `SqliteStore`. All statements are parameterized; user input is never concatenated.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::domain::{
    DirRecord, DirTotals, EntryErrorKind, ErrorEntry, ScanOutcome, ScanState, SnapshotMeta,
    WatchId, dir_flags,
};

use super::super::StorageError;

pub(crate) fn quick_check(connection: &Connection) -> Result<(), StorageError> {
    let result: String = connection
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(|error| StorageError::Corrupt(error.to_string()))?;
    if result == "ok" {
        Ok(())
    } else {
        Err(StorageError::Corrupt(result))
    }
}

pub(crate) fn commit_full_scan(
    connection: &mut Connection,
    watch_id: &WatchId,
    outcome: &ScanOutcome,
    retain: u32,
) -> Result<SnapshotMeta, StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let root = outcome.dirs.first().ok_or(StorageError::NotFound)?;

    // watch_state keeps serving the overview delta: after a commit, `previous` is the old `current`.
    // Read those pointers before eviction, then delete the oldest snapshots before inserting so the
    // freed pages are reused by the new snapshot inside this transaction.
    let (current, _previous): (Option<i64>, Option<i64>) = transaction
        .query_row(
            "SELECT current_scan_id, previous_scan_id FROM watch_state WHERE watch_id = ?1",
            params![watch_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .unwrap_or((None, None));
    let ids: Vec<i64> = {
        let mut statement = transaction
            .prepare("SELECT scan_id FROM scans WHERE watch_id = ?1 ORDER BY scan_id DESC")?;
        let rows = statement.query_map(params![watch_id.as_str()], |row| row.get(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    // The store never drops the snapshot about to become `previous`, even if a caller bypasses config validation.
    let retain = retain.max(2) as usize;
    let evict = ids.len().saturating_add(1).saturating_sub(retain);
    for old in ids.iter().rev().take(evict) {
        // Clear both references before deleting, or the foreign key will reject the deletion.
        transaction.execute(
            "UPDATE watch_state SET current_scan_id = NULL WHERE watch_id = ?1 AND current_scan_id = ?2",
            params![watch_id.as_str(), old],
        )?;
        transaction.execute(
            "UPDATE watch_state SET previous_scan_id = NULL WHERE watch_id = ?1 AND previous_scan_id = ?2",
            params![watch_id.as_str(), old],
        )?;
        transaction.execute("DELETE FROM scans WHERE scan_id = ?1", params![old])?;
    }

    let scan_id = insert_scan(&transaction, watch_id, outcome, &root.totals)?;
    insert_dirs(&transaction, scan_id, &outcome.dirs)?;
    insert_errors(&transaction, scan_id, &outcome.errors.entries)?;
    insert_error_counts(&transaction, scan_id, &outcome.errors.by_kind)?;

    transaction.execute(
        "INSERT INTO watch_state (watch_id, current_scan_id, previous_scan_id,
             last_attempt_status, last_attempt_at, last_attempt_message)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(watch_id) DO UPDATE SET
             current_scan_id = excluded.current_scan_id,
             previous_scan_id = excluded.previous_scan_id,
             last_attempt_status = excluded.last_attempt_status,
             last_attempt_at = excluded.last_attempt_at,
             last_attempt_message = excluded.last_attempt_message",
        params![
            watch_id.as_str(),
            scan_id,
            current,
            attempt_status(outcome.status),
            outcome.finished_at.to_string(),
            Option::<String>::None,
        ],
    )?;

    transaction.commit()?;

    Ok(snapshot_meta(scan_id, watch_id, outcome, &root.totals))
}

pub(crate) fn apply_subtree_refresh(
    connection: &mut Connection,
    watch_id: &WatchId,
    outcome: &ScanOutcome,
) -> Result<SnapshotMeta, StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current: Option<i64> = transaction
        .query_row(
            "SELECT current_scan_id FROM watch_state WHERE watch_id = ?1",
            params![watch_id.as_str()],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let scan_id = current.ok_or(StorageError::NotFound)?;

    let subtree_path = match &outcome.scope {
        crate::domain::ScanScope::Subtree { path } => path.clone(),
        crate::domain::ScanScope::Full => return Err(StorageError::NotFound),
    };
    let target: Option<(u64, Option<u64>)> = transaction
        .query_row(
            "SELECT dir_id, parent_id FROM dir_stats WHERE scan_id = ?1 AND path = ?2",
            params![scan_id, subtree_path],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (target_id, parent_id) = target.ok_or(StorageError::NotFound)?;

    // Path-prefix deletion: the range [P/, P0) covers all paths under P.
    let descendant_lower = format!("{subtree_path}/");
    let descendant_upper = format!("{subtree_path}0");
    transaction.execute(
        "DELETE FROM top_files WHERE scan_id = ?1 AND dir_id IN (
           SELECT dir_id FROM dir_stats
           WHERE scan_id = ?1 AND (path = ?2 OR (path >= ?3 AND path < ?4))
         )",
        params![scan_id, subtree_path, descendant_lower, descendant_upper],
    )?;
    transaction.execute(
        "DELETE FROM dir_stats WHERE scan_id = ?1 AND path >= ?2 AND path < ?3",
        params![scan_id, descendant_lower, descendant_upper],
    )?;
    transaction.execute(
        "DELETE FROM dir_stats WHERE scan_id = ?1 AND dir_id = ?2",
        params![scan_id, target_id],
    )?;

    let base: i64 = transaction
        .query_row(
            "SELECT COALESCE(MAX(dir_id), 0) FROM dir_stats WHERE scan_id = ?1",
            params![scan_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    insert_dirs_with_base(&transaction, scan_id, &outcome.dirs, base, parent_id)?;

    // Recompute totals along the ancestor chain and add TOTALS_PARTIAL to each affected ancestor.
    if let Some(mut ancestor) = parent_id {
        loop {
            recompute_ancestor(&transaction, scan_id, ancestor)?;
            let next: Option<u64> = transaction
                .query_row(
                    "SELECT parent_id FROM dir_stats WHERE scan_id = ?1 AND dir_id = ?2",
                    params![scan_id, ancestor],
                    |row| row.get(0),
                )
                .optional()?
                .flatten();
            match next {
                Some(next) => ancestor = next,
                None => break,
            }
        }
    }

    let errors_total = replace_subtree_errors(
        &transaction,
        scan_id,
        &subtree_path,
        &outcome.errors.entries,
        outcome.errors.total,
        &outcome.errors.by_kind,
    )?;
    let status = if errors_total == 0 {
        "complete"
    } else {
        "incomplete"
    };
    let (logical, allocated, total_files, total_dirs, errors): (u64, u64, u64, u64, u32) =
        transaction.query_row(
            "SELECT logical_size, allocated_size, total_files, total_dirs, subtree_errors
                 FROM dir_stats WHERE scan_id = ?1 AND dir_id = 0",
            params![scan_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )?;
    transaction.execute(
        "UPDATE scans SET status = ?2, logical_size = ?3, allocated_size = ?4,
             total_files = ?5, total_dirs = ?6, subtree_errors = ?7, errors_total = ?8,
             partial_refresh_count = partial_refresh_count + 1, last_partial_at = ?9
         WHERE scan_id = ?1",
        params![
            scan_id,
            status,
            logical,
            allocated,
            total_files,
            total_dirs,
            errors,
            errors_total,
            outcome.finished_at.to_string(),
        ],
    )?;
    transaction.execute(
        "UPDATE watch_state SET last_attempt_status = ?2, last_attempt_at = ?3,
             last_attempt_message = ?4 WHERE watch_id = ?1",
        params![
            watch_id.as_str(),
            status,
            outcome.finished_at.to_string(),
            Option::<String>::None,
        ],
    )?;
    let current_meta = super::queries_read::load_scan_meta(&transaction, scan_id)?;
    transaction.commit()?;
    Ok(current_meta)
}

/// Replace error entries within a subtree, retain old entries outside it, and return the new total error count.
///
/// `scan_errors` has no subtree column, so ownership is determined by the relative path prefix; renumber before writing back,
/// to avoid conflicting with the retained `seq` primary keys.
fn replace_subtree_errors(
    transaction: &Transaction<'_>,
    scan_id: i64,
    subtree_path: &str,
    entries: &[ErrorEntry],
    total: u32,
    by_kind: &std::collections::BTreeMap<EntryErrorKind, u32>,
) -> Result<u32, StorageError> {
    let lower = format!("{subtree_path}/");
    let upper = format!("{subtree_path}0");
    let retained: Vec<ErrorEntry> = {
        let mut statement = transaction.prepare(
            "SELECT path, kind, message FROM scan_errors
             WHERE scan_id = ?1 AND NOT (path = ?2 OR (path >= ?3 AND path < ?4))
             ORDER BY seq",
        )?;
        let rows = statement.query_map(params![scan_id, subtree_path, lower, upper], |row| {
            let kind: String = row.get(1)?;
            Ok(ErrorEntry {
                path: row.get(0)?,
                kind: error_kind_from_str(&kind),
                message: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    transaction.execute(
        "DELETE FROM scan_errors WHERE scan_id = ?1",
        params![scan_id],
    )?;
    let mut statement = transaction.prepare(
        "INSERT INTO scan_errors (scan_id, seq, path, kind, message) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (seq, entry) in retained.iter().chain(entries.iter()).enumerate() {
        statement.execute(params![
            scan_id,
            seq as u32,
            entry.path,
            error_kind(entry.kind),
            entry.message,
        ])?;
    }
    // Rebuild the complete count table from retained outside-subtree details plus the refreshed
    // subtree's full counters, so the sum still matches the reported total.
    transaction.execute(
        "DELETE FROM scan_error_counts WHERE scan_id = ?1",
        params![scan_id],
    )?;
    let mut counts = std::collections::BTreeMap::new();
    for entry in &retained {
        *counts.entry(entry.kind).or_insert(0_u32) += 1;
    }
    for (kind, count) in by_kind {
        let target = counts.entry(*kind).or_insert(0);
        *target = target.saturating_add(*count);
    }
    insert_error_counts(transaction, scan_id, &counts)?;
    Ok(u32::try_from(retained.len())
        .unwrap_or(u32::MAX)
        .saturating_add(total))
}

fn recompute_ancestor(
    transaction: &Transaction<'_>,
    scan_id: i64,
    dir_id: u64,
) -> Result<(), StorageError> {
    transaction.execute(
        "UPDATE dir_stats SET
             logical_size = own_logical_size + COALESCE((
               SELECT SUM(logical_size) FROM dir_stats c
               WHERE c.scan_id = dir_stats.scan_id AND c.parent_id = dir_stats.dir_id), 0),
             allocated_size = own_allocated_size + COALESCE((
               SELECT SUM(allocated_size) FROM dir_stats c
               WHERE c.scan_id = dir_stats.scan_id AND c.parent_id = dir_stats.dir_id), 0),
             total_files = direct_files + COALESCE((
               SELECT SUM(total_files) FROM dir_stats c
               WHERE c.scan_id = dir_stats.scan_id AND c.parent_id = dir_stats.dir_id), 0),
             total_dirs = 1 + COALESCE((
               SELECT SUM(total_dirs) FROM dir_stats c
               WHERE c.scan_id = dir_stats.scan_id AND c.parent_id = dir_stats.dir_id), 0),
             subtree_errors = errors_here + COALESCE((
               SELECT SUM(subtree_errors) FROM dir_stats c
               WHERE c.scan_id = dir_stats.scan_id AND c.parent_id = dir_stats.dir_id), 0),
             flags = flags | ?3
         WHERE scan_id = ?1 AND dir_id = ?2",
        params![scan_id, dir_id, dir_flags::TOTALS_PARTIAL],
    )?;
    Ok(())
}

fn snapshot_meta(
    scan_id: i64,
    watch_id: &WatchId,
    outcome: &ScanOutcome,
    totals: &DirTotals,
) -> SnapshotMeta {
    SnapshotMeta {
        scan_id,
        watch_id: watch_id.clone(),
        status: outcome.status,
        started_at: outcome.started_at,
        finished_at: outcome.finished_at,
        totals: *totals,
        vanished: outcome.vanished,
        hardlink_skipped: outcome.hardlink_skipped,
        hardlink_skipped_bytes: outcome.hardlink_skipped_bytes,
        errors_total: outcome.errors.total,
        config_digest: outcome.config_digest.clone(),
        partial_refresh_count: 0,
        last_partial_at: None,
    }
}

fn attempt_status(status: ScanState) -> &'static str {
    match status {
        ScanState::Complete => "complete",
        _ => "incomplete",
    }
}

pub(crate) fn status_from_str(text: &str) -> ScanState {
    match text {
        "complete" => ScanState::Complete,
        _ => ScanState::Incomplete,
    }
}

fn insert_scan(
    transaction: &Transaction<'_>,
    watch_id: &WatchId,
    outcome: &ScanOutcome,
    totals: &DirTotals,
) -> Result<i64, StorageError> {
    transaction.execute(
        "INSERT INTO scans (watch_id, status, started_at, finished_at, logical_size,
             allocated_size, total_files, total_dirs, subtree_errors, vanished,
             hardlink_skipped, hardlink_skipped_bytes, errors_total, config_digest)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            watch_id.as_str(),
            attempt_status(outcome.status),
            outcome.started_at.to_string(),
            outcome.finished_at.to_string(),
            totals.logical_size,
            totals.allocated_size,
            totals.total_files,
            totals.total_dirs,
            totals.subtree_errors,
            outcome.vanished,
            outcome.hardlink_skipped,
            outcome.hardlink_skipped_bytes,
            outcome.errors.total,
            outcome.config_digest,
        ],
    )?;
    Ok(transaction.last_insert_rowid())
}

fn insert_dirs(
    transaction: &Transaction<'_>,
    scan_id: i64,
    dirs: &[DirRecord],
) -> Result<(), StorageError> {
    // Insert in path lexicographic order so the dir_stats_path index is written sequentially. After a depth-first traversal the discovery order
    // is no longer close to lexicographic order; random writes on a deep tree with a million directories significantly reduce index page fill factor.
    let mut order: Vec<usize> = (0..dirs.len()).collect();
    order.sort_by_key(|&index| &dirs[index].path);
    let mut remap = vec![0_u64; dirs.len()];
    for (new, &old) in order.iter().enumerate() {
        remap[old] = new as u64;
    }
    let sorted: Vec<DirRecord> = order
        .iter()
        .map(|&old| {
            let mut dir = dirs[old].clone();
            if let Some(parent) = dir.parent_id {
                dir.parent_id = Some(remap[parent as usize]);
            }
            dir
        })
        .collect();
    // base is the largest allocated dir_id; -1 makes the root start at 0, satisfying invariant I-3.
    insert_dirs_with_base(transaction, scan_id, &sorted, -1, None)
}

fn insert_dirs_with_base(
    transaction: &Transaction<'_>,
    scan_id: i64,
    dirs: &[DirRecord],
    base: i64,
    root_parent: Option<u64>,
) -> Result<(), StorageError> {
    let mut statement = transaction.prepare(
        "INSERT INTO dir_stats (scan_id, dir_id, parent_id, name, depth, path,
             own_logical_size, own_allocated_size, direct_files, direct_dirs, symlinks,
             others, excluded, errors_here, logical_size, allocated_size, total_files,
             total_dirs, subtree_errors, flags, scanned_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                 ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
    )?;
    for (index, dir) in dirs.iter().enumerate() {
        let dir_id = base + index as i64 + 1;
        // The parent_id values in the result set are 0-based, so an offset must be added consistently on insert;
        // the root has no result-set parent, so use the original parent from the snapshot.
        let parent = if index == 0 {
            root_parent.map(|parent| parent as i64)
        } else {
            dir.parent_id.map(|parent| base + parent as i64 + 1)
        };
        statement.execute(params![
            scan_id,
            dir_id,
            parent,
            dir.name,
            dir.depth,
            dir.path,
            dir.own.logical_size,
            dir.own.allocated_size,
            dir.own.direct_files,
            dir.own.direct_dirs,
            dir.own.symlinks,
            dir.own.others,
            dir.own.excluded,
            dir.own.errors_here,
            dir.totals.logical_size,
            dir.totals.allocated_size,
            dir.totals.total_files,
            dir.totals.total_dirs,
            dir.totals.subtree_errors,
            dir.flags,
            dir.scanned_at.to_string(),
        ])?;
    }
    insert_top_files(transaction, scan_id, dirs, base)?;
    Ok(())
}

fn insert_top_files(
    transaction: &Transaction<'_>,
    scan_id: i64,
    dirs: &[DirRecord],
    base: i64,
) -> Result<(), StorageError> {
    let mut statement = transaction.prepare(
        "INSERT INTO top_files (scan_id, dir_id, seq, name, allocated_size, logical_size)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (index, dir) in dirs.iter().enumerate() {
        let dir_id = base + index as i64 + 1;
        for (seq, file) in dir.top_files.iter().enumerate() {
            statement.execute(params![
                scan_id,
                dir_id,
                seq as u32,
                file.name,
                file.allocated_size,
                file.logical_size,
            ])?;
        }
    }
    Ok(())
}

fn insert_errors(
    transaction: &Transaction<'_>,
    scan_id: i64,
    entries: &[ErrorEntry],
) -> Result<(), StorageError> {
    let mut statement = transaction.prepare(
        "INSERT INTO scan_errors (scan_id, seq, path, kind, message) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (index, entry) in entries.iter().enumerate() {
        statement.execute(params![
            scan_id,
            index as u32,
            entry.path,
            error_kind(entry.kind),
            entry.message,
        ])?;
    }
    Ok(())
}

fn insert_error_counts(
    transaction: &Transaction<'_>,
    scan_id: i64,
    by_kind: &std::collections::BTreeMap<EntryErrorKind, u32>,
) -> Result<(), StorageError> {
    let mut statement = transaction
        .prepare("INSERT INTO scan_error_counts (scan_id, kind, count) VALUES (?1, ?2, ?3)")?;
    for (kind, count) in by_kind {
        statement.execute(params![scan_id, error_kind(*kind), count])?;
    }
    Ok(())
}

fn error_kind(kind: EntryErrorKind) -> &'static str {
    match kind {
        EntryErrorKind::PermissionDenied => "permission_denied",
        EntryErrorKind::Io => "io",
        EntryErrorKind::ResourceExhausted => "resource_exhausted",
        EntryErrorKind::Other => "other",
    }
}

pub(crate) fn error_kind_from_str(text: &str) -> EntryErrorKind {
    match text {
        "permission_denied" => EntryErrorKind::PermissionDenied,
        "resource_exhausted" => EntryErrorKind::ResourceExhausted,
        "other" => EntryErrorKind::Other,
        _ => EntryErrorKind::Io,
    }
}
