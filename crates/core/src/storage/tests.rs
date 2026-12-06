//! Persistence layer tests.

// Panicking directly when a fixture fails makes it possible to identify the specific case, so unwrap/expect is allowed here.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use crate::domain::{
    DirOwn, DirRecord, DirTotals, ErrorList, ErrorListBuilder, ScanOutcome, ScanScope, ScanState,
    SystemClock, Timestamp, TopFile, WatchId, dir_flags,
};

use super::sqlite::SqliteStore;
use super::{ReadStore, StorageError, Store};

fn store(dir: &tempfile::TempDir) -> SqliteStore {
    SqliteStore::open(&dir.path().join("dirscope.db")).expect("open store")
}

fn outcome(root_size: u64, status: ScanState) -> ScanOutcome {
    ScanOutcome {
        scope: ScanScope::Full,
        status,
        started_at: Timestamp::UNIX_EPOCH,
        finished_at: Timestamp::from_nanoseconds(1_000_000_000).unwrap(),
        dirs: vec![
            DirRecord {
                dir_id: 0,
                parent_id: None,
                name: String::new(),
                depth: 0,
                path: String::new(),
                own: DirOwn {
                    logical_size: root_size,
                    direct_files: 1,
                    ..DirOwn::default()
                },
                totals: DirTotals {
                    logical_size: root_size,
                    allocated_size: root_size,
                    total_files: 1,
                    total_dirs: 1,
                    ..DirTotals::default()
                },
                flags: 0,
                scanned_at: Timestamp::UNIX_EPOCH,
                top_files: vec![TopFile {
                    name: "root.bin".to_owned(),
                    allocated_size: 80,
                    logical_size: 40,
                }],
            },
            DirRecord {
                dir_id: 1,
                parent_id: Some(0),
                name: "a".to_owned(),
                depth: 1,
                path: "a".to_owned(),
                own: DirOwn {
                    logical_size: 10,
                    direct_files: 1,
                    ..DirOwn::default()
                },
                totals: DirTotals {
                    logical_size: 10,
                    allocated_size: 10,
                    total_files: 1,
                    total_dirs: 1,
                    ..DirTotals::default()
                },
                flags: 0,
                scanned_at: Timestamp::UNIX_EPOCH,
                top_files: vec![TopFile {
                    name: "child.bin".to_owned(),
                    allocated_size: 40,
                    logical_size: 10,
                }],
            },
        ],
        errors: ErrorList::default(),
        vanished: 0,
        hardlink_skipped: 0,
        hardlink_skipped_bytes: 0,
        allocated_is_estimate: false,
        config_digest: "digest".to_owned(),
    }
}

#[test]
fn storage_error_counts_cover_all_errors_beyond_detail_cap() {
    use crate::domain::{EntryErrorKind, ErrorEntry, ErrorList};

    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    let mut scan = outcome(100, ScanState::Complete);
    let mut entries = Vec::new();
    for index in 0..1500 {
        let kind = if index % 3 == 0 {
            EntryErrorKind::PermissionDenied
        } else {
            EntryErrorKind::Io
        };
        entries.push(ErrorEntry {
            path: format!("/w/e{index:04}"),
            kind,
            message: "failed".to_owned(),
        });
    }
    let expected_total = entries.len() as u32;
    let mut by_kind = std::collections::BTreeMap::new();
    for entry in &entries {
        *by_kind.entry(entry.kind).or_insert(0_u32) += 1;
    }
    // Detail storage is capped; counters must still cover the full scan.
    entries.truncate(1000);
    scan.errors = ErrorList {
        entries,
        total: expected_total,
        by_kind,
    };
    let meta = store.commit_full_scan(&id, &scan, 5).unwrap();
    let counts = store.error_counts(meta.scan_id).unwrap();
    let sum: u32 = counts.iter().map(|(_, count)| *count).sum();
    assert_eq!(sum, expected_total, "分类合计必须等于完整错误总数");
    for (kind, expected) in scan.errors.by_kind {
        assert_eq!(
            counts.iter().find(|(k, _)| *k == kind).map(|(_, c)| *c),
            Some(expected),
            "分类 {kind:?} 的计数必须完整持久化"
        );
    }
}

#[test]
fn storage_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    let result = store
        .commit_full_scan(&id, &outcome(100, ScanState::Complete), 5)
        .unwrap();
    assert_eq!(result.totals.logical_size, 100);
    let (current, previous) = store.snapshots(&id).unwrap().unwrap();
    assert_eq!(current.scan_id, result.scan_id);
    assert!(previous.is_none());
    assert_eq!(store.children(current.scan_id, 0).unwrap().len(), 1);
    assert_eq!(store.dir(current.scan_id, "a").unwrap().unwrap().name, "a");
    assert_eq!(
        store.top_files(current.scan_id, 0, 10).unwrap(),
        vec![TopFile {
            name: "root.bin".to_owned(),
            allocated_size: 80,
            logical_size: 40,
        }]
    );
    assert_eq!(store.top_files(current.scan_id, 1, 10).unwrap().len(), 1);
    assert!(store.top_files(current.scan_id, 0, 0).unwrap().is_empty());
    assert_eq!(
        store
            .directories_up_to_depth(current.scan_id, 1)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn storage_persists_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    {
        let store = store(&dir);
        store
            .commit_full_scan(&id, &outcome(100, ScanState::Complete), 5)
            .unwrap();
    }
    let store = store(&dir);
    let (current, _) = store.snapshots(&id).unwrap().unwrap();
    assert_eq!(current.totals.logical_size, 100);
}

#[test]
fn storage_snapshot_retention_keeps_last_five_and_history_is_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    let mut scan_ids = Vec::new();
    for size in [100, 200, 300, 400, 500, 600, 700] {
        let mut scan = outcome(size, ScanState::Complete);
        scan.config_digest = format!("digest-{size}");
        let meta = store.commit_full_scan(&id, &scan, 5).unwrap();
        scan_ids.push(meta.scan_id);
    }
    let history = store.snapshot_history(&id, 20).unwrap();
    assert_eq!(history.len(), 5);
    assert_eq!(
        history.iter().map(|meta| meta.scan_id).collect::<Vec<_>>(),
        scan_ids[2..].iter().rev().copied().collect::<Vec<_>>(),
        "history must be newest first and retain the last five"
    );
    assert_eq!(
        history
            .iter()
            .map(|meta| meta.totals.logical_size)
            .collect::<Vec<_>>(),
        vec![700, 600, 500, 400, 300]
    );
    assert_eq!(store.snapshot_history(&id, 3).unwrap().len(), 3);

    let (current, previous) = store.snapshots(&id).unwrap().unwrap();
    assert_eq!(current.totals.logical_size, 700);
    assert_eq!(previous.unwrap().totals.logical_size, 600);
    for old in &scan_ids[..2] {
        assert!(
            store.top_files(*old, 0, 10).unwrap().is_empty(),
            "evicting a snapshot must cascade to its top files"
        );
    }
    assert_eq!(store.top_files(scan_ids[6], 0, 10).unwrap().len(), 1);
}

#[test]
fn storage_commit_keeps_database_at_five_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let id = WatchId::new();
    let mut snapshot = outcome(1, ScanState::Complete);
    let root = snapshot.dirs[0].clone();
    snapshot.dirs.clear();
    snapshot.dirs.push(root.clone());
    for index in 1..2000 {
        let mut child = root.clone();
        child.dir_id = index;
        child.parent_id = Some(0);
        child.name = format!("d{index}");
        child.path = format!("d{index}");
        child.depth = 1;
        snapshot.dirs.push(child);
    }
    let mut sizes = Vec::new();
    for _ in 0..12 {
        store.commit_full_scan(&id, &snapshot, 5).expect("commit");
        let connection = rusqlite::Connection::open(dir.path().join("dirscope.db"))
            .expect("checkpoint connection");
        connection
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .expect("checkpoint");
        drop(connection);
        sizes.push(
            std::fs::metadata(dir.path().join("dirscope.db"))
                .expect("database file")
                .len(),
        );
    }
    eprintln!("database sizes after twelve commits: {sizes:?}");
    assert!(
        sizes[11] < sizes[6] * 4 / 3,
        "database must reuse freed pages: {sizes:?}"
    );
}

fn deep_tree_outcome(dfs: bool) -> ScanOutcome {
    struct Raw {
        path: String,
        parent: Option<usize>,
        depth: u32,
    }
    let mut raws = vec![Raw {
        path: String::new(),
        parent: None,
        depth: 0,
    }];
    let mut frontier = vec![0_usize];
    for depth in 1..=7 {
        let mut next = Vec::new();
        for &parent in &frontier {
            for index in 0..4 {
                let path = if raws[parent].path.is_empty() {
                    format!("d{index}")
                } else {
                    format!("{}/d{index}", raws[parent].path)
                };
                next.push(raws.len());
                raws.push(Raw {
                    path,
                    parent: Some(parent),
                    depth,
                });
            }
        }
        frontier = next;
    }

    fn walk(raws: &[Raw], index: usize, out: &mut Vec<usize>) {
        out.push(index);
        for child in 0..raws.len() {
            if raws[child].parent == Some(index) {
                walk(raws, child, out);
            }
        }
    }
    let mut order = Vec::new();
    if dfs {
        walk(&raws, 0, &mut order);
    } else {
        order.extend(0..raws.len());
    }
    let mut remap = vec![0_u64; raws.len()];
    for (new, &old) in order.iter().enumerate() {
        remap[old] = new as u64;
    }

    let template = outcome(1, ScanState::Complete);
    let root = template.dirs[0].clone();
    let mut dirs = Vec::new();
    for (new, &old) in order.iter().enumerate() {
        let raw = &raws[old];
        let mut dir = root.clone();
        dir.dir_id = new as u64;
        dir.parent_id = raw.parent.map(|parent| remap[parent]);
        dir.path = raw.path.clone();
        dir.name = raw.path.rsplit('/').next().unwrap_or("").to_owned();
        dir.depth = raw.depth;
        dirs.push(dir);
    }
    ScanOutcome { dirs, ..template }
}

#[test]
fn storage_deep_tree_size_is_independent_of_traversal_order() {
    fn measure(snapshot: &ScanOutcome) -> u64 {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        store
            .commit_full_scan(&WatchId::new(), snapshot, 5)
            .unwrap();
        let connection = rusqlite::Connection::open(dir.path().join("dirscope.db")).unwrap();
        connection
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
        drop(connection);
        std::fs::metadata(dir.path().join("dirscope.db"))
            .unwrap()
            .len()
    }
    let breadth_first = measure(&deep_tree_outcome(false));
    let depth_first = measure(&deep_tree_outcome(true));
    eprintln!("deep tree sizes: bfs={breadth_first}, dfs={depth_first}");
    assert!(
        depth_first <= breadth_first * 11 / 10,
        "depth-first insertion must not bloat the database: bfs={breadth_first}, dfs={depth_first}"
    );
}

#[test]
fn storage_record_attempt() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    let at = Timestamp::from_nanoseconds(1_800_000_000_000_000_000).unwrap();
    store
        .record_attempt(&id, ScanState::Cancelled, Some("user cancelled"), at)
        .unwrap();
    let status = store.watch_status(&id).unwrap();
    assert_eq!(status.last_attempt_at, Some(at));
    assert_eq!(status.last_attempt_status, Some(ScanState::Cancelled));
    assert_eq!(
        status.last_attempt_message.as_deref(),
        Some("user cancelled")
    );
}

#[test]
fn storage_subtree_refresh_recomputes_ancestors() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    store
        .commit_full_scan(&id, &outcome(100, ScanState::Complete), 5)
        .unwrap();
    let (current, _) = store.snapshots(&id).unwrap().unwrap();

    let mut refreshed = outcome(999, ScanState::Complete);
    refreshed.scope = ScanScope::Subtree {
        path: "a".to_owned(),
    };
    // Subtree refresh produces only the subtree root, with paths relative to the watched directory root.
    refreshed.dirs.truncate(1);
    refreshed.dirs[0].path = "a".to_owned();
    refreshed.dirs[0].depth = 1;
    refreshed.dirs[0].parent_id = Some(0);
    refreshed.dirs[0].top_files = vec![TopFile {
        name: "fresh.bin".to_owned(),
        allocated_size: 16,
        logical_size: 8,
    }];
    store.apply_subtree_refresh(&id, &refreshed).unwrap();

    let refreshed_dir = store.dir(current.scan_id, "a").unwrap().unwrap();
    assert_eq!(
        store
            .top_files(current.scan_id, refreshed_dir.dir_id, 10)
            .unwrap()
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        vec!["fresh.bin"]
    );
    let root = store.dir(current.scan_id, "").unwrap().unwrap();
    assert_ne!(root.flags & dir_flags::TOTALS_PARTIAL, 0);
    assert_eq!(root.totals.logical_size, 1099);
    let (after, _) = store.snapshots(&id).unwrap().unwrap();
    assert_eq!(after.partial_refresh_count, 1);
}

#[test]
fn storage_subtree_refresh_without_snapshot_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    let mut result = outcome(100, ScanState::Complete);
    result.scope = ScanScope::Subtree {
        path: "a".to_owned(),
    };
    assert!(matches!(
        store.apply_subtree_refresh(&id, &result),
        Err(StorageError::NotFound)
    ));
}

#[test]
fn storage_subtree_refresh_syncs_status_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    store
        .commit_full_scan(&id, &outcome(100, ScanState::Complete), 5)
        .unwrap();

    let mut refreshed = outcome(120, ScanState::Incomplete);
    refreshed.scope = ScanScope::Subtree {
        path: "a".to_owned(),
    };
    refreshed.dirs.truncate(1);
    refreshed.dirs[0].path = "a".to_owned();
    refreshed.dirs[0].depth = 1;
    refreshed.dirs[0].parent_id = Some(0);
    let mut errors = ErrorListBuilder::default();
    errors.push_at(
        "a/secret",
        crate::domain::EntryErrorKind::PermissionDenied,
        "denied",
    );
    refreshed.errors = errors.into_list();

    let meta = store.apply_subtree_refresh(&id, &refreshed).unwrap();
    assert_eq!(meta.status, ScanState::Incomplete);
    assert_eq!(meta.errors_total, 1);
    let details = store.errors(meta.scan_id, 0, 10).unwrap();
    assert_eq!(details.len(), 1);
    assert_eq!(details[0].path, "a/secret");

    let mut healed = outcome(110, ScanState::Complete);
    healed.scope = ScanScope::Subtree {
        path: "a".to_owned(),
    };
    healed.dirs.truncate(1);
    healed.dirs[0].path = "a".to_owned();
    healed.dirs[0].depth = 1;
    healed.dirs[0].parent_id = Some(0);
    let meta = store.apply_subtree_refresh(&id, &healed).unwrap();
    assert_eq!(meta.status, ScanState::Complete);
    assert_eq!(meta.errors_total, 0);
    assert!(store.errors(meta.scan_id, 0, 10).unwrap().is_empty());
}

#[test]
fn storage_subtree_refresh_preserves_errors_outside_subtree() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    let mut seeded = outcome(100, ScanState::Incomplete);
    let mut errors = ErrorListBuilder::default();
    errors.push_at("b/old", crate::domain::EntryErrorKind::Io, "old error");
    seeded.errors = errors.into_list();
    store.commit_full_scan(&id, &seeded, 5).unwrap();

    let mut refreshed = outcome(120, ScanState::Incomplete);
    refreshed.scope = ScanScope::Subtree {
        path: "a".to_owned(),
    };
    refreshed.dirs.truncate(1);
    refreshed.dirs[0].path = "a".to_owned();
    refreshed.dirs[0].depth = 1;
    refreshed.dirs[0].parent_id = Some(0);
    let mut errors = ErrorListBuilder::default();
    errors.push_at(
        "a/secret",
        crate::domain::EntryErrorKind::PermissionDenied,
        "denied",
    );
    refreshed.errors = errors.into_list();

    let meta = store.apply_subtree_refresh(&id, &refreshed).unwrap();
    assert_eq!(meta.errors_total, 2);
    let paths: Vec<String> = store
        .errors(meta.scan_id, 0, 10)
        .unwrap()
        .into_iter()
        .map(|entry| entry.path)
        .collect();
    assert_eq!(paths, vec!["b/old".to_owned(), "a/secret".to_owned()]);

    let mut healed = outcome(110, ScanState::Complete);
    healed.scope = ScanScope::Subtree {
        path: "a".to_owned(),
    };
    healed.dirs.truncate(1);
    healed.dirs[0].path = "a".to_owned();
    healed.dirs[0].depth = 1;
    healed.dirs[0].parent_id = Some(0);
    let meta = store.apply_subtree_refresh(&id, &healed).unwrap();
    assert_eq!(meta.status, ScanState::Incomplete, "outside error remains");
    assert_eq!(meta.errors_total, 1);
    let details = store.errors(meta.scan_id, 0, 10).unwrap();
    assert_eq!(details.len(), 1);
    assert_eq!(details[0].path, "b/old");
}

#[test]
fn storage_delete_and_reconcile() {
    let dir = tempfile::tempdir().unwrap();
    let keep = WatchId::new();
    let orphan = WatchId::new();
    let store = store(&dir);
    store
        .commit_full_scan(&keep, &outcome(1, ScanState::Complete), 5)
        .unwrap();
    store
        .commit_full_scan(&orphan, &outcome(2, ScanState::Complete), 5)
        .unwrap();

    assert_eq!(
        store
            .delete_scans_not_in(std::slice::from_ref(&keep))
            .unwrap(),
        1
    );
    assert!(store.snapshots(&orphan).unwrap().is_none());
    store.delete_watch_data(&keep).unwrap();
    assert!(store.snapshots(&keep).unwrap().is_none());
}

#[test]
fn storage_reset_clears_all() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    store
        .commit_full_scan(&id, &outcome(1, ScanState::Complete), 5)
        .unwrap();
    store.reset().unwrap();
    assert!(store.snapshots(&id).unwrap().is_none());
}

#[test]
fn storage_errors_paged() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    let mut result = outcome(1, ScanState::Incomplete);
    let mut errors = ErrorListBuilder::default();
    errors.push_at("a", crate::domain::EntryErrorKind::Io, "first");
    errors.push_at("b", crate::domain::EntryErrorKind::Io, "second");
    result.errors = errors.into_list();
    let meta = store.commit_full_scan(&id, &result, 5).unwrap();
    let page = store.errors(meta.scan_id, 0, 1).unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].message, "first");
    assert_eq!(
        store.errors(meta.scan_id, 1, 1).unwrap()[0].message,
        "second"
    );
}

#[test]
fn storage_migrates_v1_to_v2() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dirscope.db");
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "PRAGMA user_version = 1;
                 CREATE TABLE scans (scan_id INTEGER PRIMARY KEY, watch_id TEXT NOT NULL);
                 CREATE TABLE dir_stats (
                   scan_id INTEGER NOT NULL REFERENCES scans(scan_id) ON DELETE CASCADE,
                   dir_id INTEGER NOT NULL,
                   PRIMARY KEY (scan_id, dir_id)
                 );",
            )
            .unwrap();
    }
    let _store = store(&dir);
    let connection = rusqlite::Connection::open(&path).unwrap();
    let version: u32 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 3);
    let tables: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'top_files'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tables, 1);
    let indexes: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'scans_watch_id_scan_id'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(indexes, 1, "v2 migration must add the history index");
}

#[test]
fn storage_schema_too_new_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dirscope.db");
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch("PRAGMA user_version = 999")
            .unwrap();
    }
    assert!(matches!(
        SqliteStore::open(&path),
        Err(StorageError::SchemaTooNew)
    ));
}

#[test]
fn storage_deferred_open_can_verify_later() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dirscope.db");
    drop(store(&dir));

    let deferred = SqliteStore::open_deferred_check(&path).expect("deferred open");
    deferred
        .integrity_check()
        .expect("healthy database passes the deferred check");
}

#[test]
fn storage_corrupt_database_is_detected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dirscope.db");
    std::fs::write(&path, b"not a sqlite database").unwrap();
    assert!(matches!(
        SqliteStore::open(&path),
        Err(StorageError::Corrupt(_))
    ));
}

#[test]
fn storage_large_non_database_file_is_rejected_by_header() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dirscope.db");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(64 * 1024 * 1024).unwrap();
    assert!(matches!(
        SqliteStore::open(&path),
        Err(StorageError::Corrupt(_))
    ));
}

#[test]
fn storage_recover_corrupt_database_renames() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dirscope.db");
    std::fs::write(&path, b"garbage").unwrap();
    let renamed = super::sqlite::recover_corrupt_database(dir.path(), &SystemClock).unwrap();
    assert!(!path.exists());
    assert!(renamed.exists());
    assert!(renamed.to_string_lossy().contains("dirscope.db.corrupt-"));
}

#[test]
fn storage_recover_corrupt_database_renames_wal_and_shm() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dirscope.db");
    std::fs::write(&path, b"garbage").unwrap();
    std::fs::write(dir.path().join("dirscope.db-wal"), b"wal").unwrap();
    std::fs::write(dir.path().join("dirscope.db-shm"), b"shm").unwrap();

    let renamed = super::sqlite::recover_corrupt_database(dir.path(), &SystemClock).unwrap();
    assert!(!dir.path().join("dirscope.db-wal").exists());
    assert!(!dir.path().join("dirscope.db-shm").exists());
    let name = renamed.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        std::fs::read(renamed.with_file_name(format!("{name}-wal"))).unwrap(),
        b"wal"
    );
    assert_eq!(
        std::fs::read(renamed.with_file_name(format!("{name}-shm"))).unwrap(),
        b"shm"
    );
}

#[test]
fn storage_schema_probe_does_not_misclassify_busy_as_corrupt() {
    let busy = rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
        Some("database is locked".to_owned()),
    );
    assert!(matches!(
        super::sqlite::classify_schema_error(busy),
        StorageError::Sqlite(_)
    ));
    let not_database = rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_NOTADB),
        Some("file is not a database".to_owned()),
    );
    assert!(matches!(
        super::sqlite::classify_schema_error(not_database),
        StorageError::Corrupt(_)
    ));
}

#[test]
fn storage_recover_corrupt_database_rolls_back_wal_rename_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dirscope.db");
    std::fs::write(&path, b"garbage").unwrap();
    std::fs::write(dir.path().join("dirscope.db-wal"), b"wal").unwrap();
    std::fs::write(dir.path().join("dirscope.db-shm"), b"shm").unwrap();

    let result =
        super::sqlite::recover_corrupt_database_with(dir.path(), &SystemClock, |from, to| {
            if to.to_string_lossy().ends_with("-shm") {
                return Err(std::io::Error::other("injected SHM rename failure"));
            }
            std::fs::rename(from, to)
        });
    assert!(result.is_err(), "WAL rename failure must be reported");
    assert!(
        path.exists(),
        "main database must remain in place on failure"
    );
    assert!(
        dir.path().join("dirscope.db-wal").exists(),
        "original WAL must remain in place on failure"
    );
}

#[test]
fn storage_atomicity_on_failed_batch() {
    let dir = tempfile::tempdir().unwrap();
    let id = WatchId::new();
    let store = store(&dir);
    store
        .commit_full_scan(&id, &outcome(100, ScanState::Complete), 5)
        .unwrap();
    // Inject a trigger through a separate connection to make batch inserts into dir_stats fail midway.
    let connection = rusqlite::Connection::open(dir.path().join("dirscope.db")).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER fail_dir_insert BEFORE INSERT ON dir_stats
             BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
        )
        .unwrap();
    drop(connection);

    assert!(
        store
            .commit_full_scan(&id, &outcome(200, ScanState::Complete), 5)
            .is_err()
    );
    let (current, _) = store.snapshots(&id).unwrap().unwrap();
    assert_eq!(current.totals.logical_size, 100);
}
