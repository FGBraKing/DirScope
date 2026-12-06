//! Database version management and migrations.

use rusqlite::{Connection, TransactionBehavior};

use super::schema::{SCHEMA_SQL, SCHEMA_VERSION};
use crate::storage::StorageError;
use rusqlite::OptionalExtension;

/// Each migration script upgrades the database from the version corresponding to its index to the next version.
/// v1 is created by [`SCHEMA_SQL`], so slots here start from the second version.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE INDEX IF NOT EXISTS scans_watch_id_scan_id ON scans (watch_id, scan_id DESC);

CREATE TABLE IF NOT EXISTS top_files (
  scan_id        INTEGER NOT NULL REFERENCES scans(scan_id) ON DELETE CASCADE,
  dir_id         INTEGER NOT NULL,
  seq            INTEGER NOT NULL,
  name           TEXT NOT NULL,
  allocated_size INTEGER NOT NULL,
  logical_size   INTEGER NOT NULL,
  PRIMARY KEY (scan_id, dir_id, seq),
  FOREIGN KEY (scan_id, dir_id) REFERENCES dir_stats(scan_id, dir_id) ON DELETE CASCADE
);
"#,
    r#"
CREATE TABLE IF NOT EXISTS scan_error_counts (
  scan_id INTEGER NOT NULL REFERENCES scans(scan_id) ON DELETE CASCADE,
  kind    TEXT NOT NULL,
  count   INTEGER NOT NULL,
  PRIMARY KEY (scan_id, kind)
);

"#,
];
/// v2 -> v3 adds complete per-category error counts. Old databases backfill from whatever detail
/// rows exist; scans whose details were capped start with the counts available in the database.
const BACKFILL_ERROR_COUNTS: &str = r#"
INSERT INTO scan_error_counts (scan_id, kind, count)
SELECT scan_id, kind, COUNT(*) FROM scan_errors GROUP BY scan_id, kind;
"#;

/// Run migrations on open and return the post-migration version.
pub(crate) fn migrate(connection: &mut Connection) -> Result<u32, StorageError> {
    let version: u32 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("not a database") || message.contains("file is not") {
                StorageError::Corrupt(message)
            } else {
                StorageError::Open(format!("read user_version: {error}"))
            }
        })?;
    if version > SCHEMA_VERSION {
        return Err(StorageError::SchemaTooNew);
    }
    if version == 0 {
        connection
            .execute_batch(SCHEMA_SQL)
            .map_err(|error| StorageError::Open(format!("create schema: {error}")))?;
        connection
            .pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(|error| StorageError::Open(format!("set user_version: {error}")))?;
        return Ok(SCHEMA_VERSION);
    }
    if version < SCHEMA_VERSION {
        // MIGRATIONS[0] upgrades v1 -> v2; version 0 is initialized directly from SCHEMA_SQL.
        let start = version as usize - 1;
        let end = SCHEMA_VERSION as usize - 1;
        let scripts = MIGRATIONS
            .get(start..end)
            .ok_or(StorageError::CannotMigrate)?;
        for (index, script) in scripts.iter().enumerate() {
            let target = version as usize + index + 1;
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|error| StorageError::Open(error.to_string()))?;
            transaction
                .execute_batch(script)
                .map_err(|error| StorageError::Open(error.to_string()))?;
            if target == 3 {
                let exists: Option<i64> = transaction
                    .query_row(
                        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'scan_errors'",
                        [],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|error| StorageError::Open(error.to_string()))?;
                if exists.is_some() {
                    transaction
                        .execute_batch(BACKFILL_ERROR_COUNTS)
                        .map_err(|error| StorageError::Open(error.to_string()))?;
                }
            }
            transaction
                .pragma_update(None, "user_version", target as u32)
                .map_err(|error| StorageError::Open(error.to_string()))?;
            transaction
                .commit()
                .map_err(|error| StorageError::Open(error.to_string()))?;
        }
    }
    Ok(SCHEMA_VERSION)
}
