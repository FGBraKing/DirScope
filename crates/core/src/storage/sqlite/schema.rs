//! Table creation statements for schema v2.

/// Schema version, corresponding to `PRAGMA user_version`.
pub(crate) const SCHEMA_VERSION: u32 = 3;

/// Table creation SQL, executed in order.
pub(crate) const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS scans (
  scan_id                INTEGER PRIMARY KEY,
  watch_id               TEXT NOT NULL,
  status                 TEXT NOT NULL CHECK (status IN ('complete', 'incomplete')),
  started_at             TEXT NOT NULL,
  finished_at            TEXT NOT NULL,
  logical_size           INTEGER NOT NULL,
  allocated_size         INTEGER NOT NULL,
  total_files            INTEGER NOT NULL,
  total_dirs             INTEGER NOT NULL,
  subtree_errors         INTEGER NOT NULL,
  vanished               INTEGER NOT NULL,
  hardlink_skipped       INTEGER NOT NULL,
  hardlink_skipped_bytes INTEGER NOT NULL,
  errors_total           INTEGER NOT NULL,
  config_digest          TEXT NOT NULL,
  partial_refresh_count  INTEGER NOT NULL DEFAULT 0,
  last_partial_at        TEXT
);

CREATE INDEX IF NOT EXISTS scans_watch_id_scan_id ON scans (watch_id, scan_id DESC);

CREATE TABLE IF NOT EXISTS dir_stats (
  scan_id            INTEGER NOT NULL REFERENCES scans(scan_id) ON DELETE CASCADE,
  dir_id             INTEGER NOT NULL,
  parent_id          INTEGER,
  name               TEXT NOT NULL,
  depth              INTEGER NOT NULL,
  path               TEXT NOT NULL,
  own_logical_size   INTEGER NOT NULL,
  own_allocated_size INTEGER NOT NULL,
  direct_files       INTEGER NOT NULL,
  direct_dirs        INTEGER NOT NULL,
  symlinks           INTEGER NOT NULL,
  others             INTEGER NOT NULL,
  excluded           INTEGER NOT NULL,
  errors_here        INTEGER NOT NULL,
  logical_size       INTEGER NOT NULL,
  allocated_size     INTEGER NOT NULL,
  total_files        INTEGER NOT NULL,
  total_dirs         INTEGER NOT NULL,
  subtree_errors     INTEGER NOT NULL,
  flags              INTEGER NOT NULL DEFAULT 0,
  scanned_at         TEXT NOT NULL,
  PRIMARY KEY (scan_id, dir_id)
);

CREATE INDEX IF NOT EXISTS dir_stats_parent ON dir_stats (scan_id, parent_id);
CREATE INDEX IF NOT EXISTS dir_stats_path   ON dir_stats (scan_id, path);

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

CREATE TABLE IF NOT EXISTS scan_errors (
  scan_id INTEGER NOT NULL REFERENCES scans(scan_id) ON DELETE CASCADE,
  seq     INTEGER NOT NULL,
  path    TEXT NOT NULL,
  kind    TEXT NOT NULL,
  message TEXT NOT NULL,
  PRIMARY KEY (scan_id, seq)
);

CREATE TABLE IF NOT EXISTS scan_error_counts (
  scan_id INTEGER NOT NULL REFERENCES scans(scan_id) ON DELETE CASCADE,
  kind    TEXT NOT NULL,
  count   INTEGER NOT NULL,
  PRIMARY KEY (scan_id, kind)
);

CREATE TABLE IF NOT EXISTS watch_state (
  watch_id             TEXT PRIMARY KEY,
  current_scan_id      INTEGER REFERENCES scans(scan_id),
  previous_scan_id     INTEGER REFERENCES scans(scan_id),
  last_attempt_status  TEXT NOT NULL,
  last_attempt_at      TEXT,
  last_attempt_message TEXT
);
"#;
