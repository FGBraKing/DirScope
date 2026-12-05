//! Maintenance operations: record attempts, delete, and reset.

use rusqlite::{Connection, TransactionBehavior, params};

use crate::domain::{ScanState, Timestamp, WatchId};

use super::super::StorageError;

pub(crate) fn record_attempt(
    connection: &mut Connection,
    watch_id: &WatchId,
    status: ScanState,
    message: Option<&str>,
    at: Timestamp,
) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let status_text = match status {
        ScanState::Failed => "failed",
        ScanState::Cancelled => "cancelled",
        _ => "complete",
    };
    let now = at.to_string();
    transaction.execute(
        "INSERT INTO watch_state (watch_id, current_scan_id, previous_scan_id,
             last_attempt_status, last_attempt_at, last_attempt_message)
         VALUES (?1, NULL, NULL, ?2, ?3, ?4)
         ON CONFLICT(watch_id) DO UPDATE SET
             last_attempt_status = excluded.last_attempt_status,
             last_attempt_at = excluded.last_attempt_at,
             last_attempt_message = excluded.last_attempt_message",
        params![watch_id.as_str(), status_text, now, message],
    )?;
    transaction.commit()?;
    Ok(())
}

pub(crate) fn delete_watch_data(
    connection: &mut Connection,
    watch_id: &WatchId,
) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // watch_state references scans, so delete the referencing side first.
    transaction.execute(
        "DELETE FROM watch_state WHERE watch_id = ?1",
        params![watch_id.as_str()],
    )?;
    transaction.execute(
        "DELETE FROM scans WHERE watch_id = ?1",
        params![watch_id.as_str()],
    )?;
    transaction.commit()?;
    Ok(())
}

pub(crate) fn delete_scans_not_in(
    connection: &mut Connection,
    watch_ids: &[WatchId],
) -> Result<u64, StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Use a temporary table to hold the retained ids and avoid concatenating SQL placeholders.
    transaction.execute(
        "CREATE TEMP TABLE keep_watches (watch_id TEXT PRIMARY KEY)",
        [],
    )?;
    {
        let mut statement =
            transaction.prepare("INSERT INTO keep_watches (watch_id) VALUES (?1)")?;
        for id in watch_ids {
            statement.execute(params![id.as_str()])?;
        }
    }
    let orphans: Vec<String> = {
        let mut statement = transaction.prepare(
            "SELECT DISTINCT watch_id FROM scans
             WHERE watch_id NOT IN (SELECT watch_id FROM keep_watches)",
        )?;
        statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    for id in &orphans {
        transaction.execute("DELETE FROM watch_state WHERE watch_id = ?1", params![id])?;
        transaction.execute("DELETE FROM scans WHERE watch_id = ?1", params![id])?;
    }
    transaction.execute("DROP TABLE keep_watches", [])?;
    transaction.commit()?;
    Ok(orphans.len() as u64)
}

pub(crate) fn reset(connection: &mut Connection) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // watch_state references scans, so delete the referencing side first.
    for table in ["watch_state", "scan_errors", "dir_stats", "scans", "meta"] {
        transaction.execute(&format!("DELETE FROM {table}"), [])?;
    }
    transaction.commit()?;
    connection.execute_batch("VACUUM")?;
    Ok(())
}
