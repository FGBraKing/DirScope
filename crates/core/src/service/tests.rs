//! Service-layer use case tests.

// Letting fixture failures panic directly identifies the specific test case, so unwrap/expect are allowed here.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use super::app::AppService;
use super::views::SortKey;
use super::{AppPaths, FixedClock, ServiceError};
use crate::config::app_config::AppConfig;
use crate::domain::{
    DirRecord, EntryErrorKind, ErrorEntry, ErrorListBuilder, ScanFatalError, ScanOutcome,
    ScanScope, ScanState, SnapshotMeta, Timestamp, TopFile, WatchId,
};
use crate::fs::mem::MemFs;
use crate::fs::{DeviceId, EntryError, EntryStat, FollowStat, FsBackend, PathInfo};
use crate::storage::sqlite::SqliteStore;
use crate::storage::{ReadStore, StorageError, Store, WatchStatusRecord};

fn service_with_store(
    fs: MemFs,
    config: AppConfig,
) -> (AppService, Arc<dyn Store>, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    let paths = AppPaths::new(
        dir.path().join("config.toml"),
        dir.path().join("watchlist.toml"),
        dir.path().to_path_buf(),
    );
    let store: Arc<dyn Store> =
        Arc::new(SqliteStore::open(&dir.path().join("dirscope.db")).expect("store"));
    let clock = Arc::new(FixedClock::new(
        Timestamp::from_nanoseconds(1_800_000_000_000_000_000).unwrap(),
    ));
    let app = AppService::with_dependencies(
        paths,
        config,
        Vec::new(),
        Arc::clone(&store),
        Arc::new(fs),
        clock,
    );
    (app, store, dir)
}

fn service(fs: MemFs) -> (AppService, tempfile::TempDir) {
    let (app, _store, dir) = service_with_store(fs, AppConfig::default());
    (app, dir)
}

fn service_with_fs_backend(
    fs: Arc<dyn FsBackend>,
) -> (AppService, Arc<dyn Store>, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    let paths = AppPaths::new(
        dir.path().join("config.toml"),
        dir.path().join("watchlist.toml"),
        dir.path().to_path_buf(),
    );
    let store: Arc<dyn Store> =
        Arc::new(SqliteStore::open(&dir.path().join("dirscope.db")).expect("store"));
    let clock = Arc::new(FixedClock::new(
        Timestamp::from_nanoseconds(1_800_000_000_000_000_000).unwrap(),
    ));
    let app = AppService::with_dependencies(
        paths,
        AppConfig::default(),
        Vec::new(),
        Arc::clone(&store),
        fs,
        clock,
    );
    (app, store, dir)
}

fn outcome_at(finished_at: Timestamp) -> crate::domain::ScanOutcome {
    crate::domain::ScanOutcome {
        scope: ScanScope::Full,
        status: ScanState::Complete,
        started_at: finished_at,
        finished_at,
        dirs: vec![crate::domain::DirRecord {
            dir_id: 0,
            parent_id: None,
            name: String::new(),
            depth: 0,
            path: String::new(),
            own: crate::domain::DirOwn::default(),
            totals: crate::domain::DirTotals {
                logical_size: 100,
                allocated_size: 100,
                total_files: 1,
                total_dirs: 1,
                subtree_errors: 0,
            },
            flags: 0,
            scanned_at: finished_at,
            top_files: Vec::new(),
        }],
        errors: crate::domain::ErrorList::default(),
        vanished: 0,
        hardlink_skipped: 0,
        hardlink_skipped_bytes: 0,
        allocated_is_estimate: false,
        config_digest: "d".to_owned(),
    }
}

fn add(app: &AppService, path: &str) -> WatchId {
    app.add_watch(path).expect("add watch").id
}

#[test]
fn service_add_list_remove_watch() {
    let fs = MemFs::builder().dir("/w").dir("/w/a").build();
    let (app, dir) = service(fs);
    let id = add(&app, "/w");
    assert_eq!(app.watches().len(), 1);
    assert!(dir.path().join("watchlist.toml").exists());

    let nested = app.add_watch("/w/a").expect("add nested");
    let check = app.check_path("/w/a");
    assert_eq!(check.covered_by.len(), 1);
    assert_eq!(nested.canonical_path, PathBuf::from("/w/a"));

    app.remove_watch(&id, false).expect("remove");
    assert_eq!(app.watches().len(), 1);
}

#[test]
fn service_check_path_reports_missing_and_non_dir() {
    let fs = MemFs::builder().dir("/w").file("/w/f", 1).build();
    let (app, _dir) = service(fs);
    assert!(!app.check_path("/missing").exists);
    assert!(!app.check_path("/w/f").is_dir);
}

#[test]
fn service_add_watch_rejects_duplicate() {
    let fs = MemFs::builder().dir("/w").build();
    let (app, _dir) = service(fs);
    add(&app, "/w");
    assert!(matches!(
        app.add_watch("/w"),
        Err(ServiceError::Watchlist(_))
    ));
}

#[test]
fn subtree_paths_cannot_escape_the_watch_root() {
    let fs = MemFs::builder().dir("/w").file("/w/a", 100).build();
    let (app, _dir) = service(fs);
    let id = add(&app, "/w");
    for path in ["", "/absolute", "../escape", "a/../../escape"] {
        let scope = ScanScope::Subtree {
            path: path.to_owned(),
        };
        assert!(
            matches!(
                app.enqueue_scan(&id, scope.clone()),
                Err(ServiceError::InvalidArgument(_))
            ),
            "enqueue must reject subtree path {path:?}"
        );
        assert!(
            matches!(
                app.scan_blocking(&id, scope, &mut |_| {}),
                Err(ServiceError::InvalidArgument(_))
            ),
            "blocking scan must reject subtree path {path:?}"
        );
    }
}

#[test]
fn service_scan_blocking_commits_snapshot() {
    let fs = MemFs::builder()
        .dir("/w")
        .file("/w/a.txt", 100)
        .dir("/w/sub")
        .file("/w/sub/b.txt", 200)
        .build();
    let (app, _dir) = service(fs);
    let id = add(&app, "/w");
    let mut progress = Vec::new();
    let summary = app
        .scan_blocking(&id, ScanScope::Full, &mut |p| progress.push(p))
        .expect("scan");
    assert_eq!(summary.status, ScanState::Complete);
    assert!(summary.scan_id > 0);

    let overview = app.overview(SortKey::default());
    assert_eq!(overview.watches.len(), 1);
    assert!(overview.watches[0].totals.is_some());
    assert!(overview.aggregate.totals.is_some());
}

#[test]
fn service_file_lock_rejects_a_second_scan() {
    let fs = MemFs::builder().dir("/w").file("/w/a", 1).hold(1).build();
    let (app, dir) = service(fs.clone());
    let id = add(&app, "/w");

    let first_app = app.clone();
    let first_id = id.clone();
    let first = std::thread::spawn(move || {
        first_app.scan_blocking(&first_id, ScanScope::Full, &mut |_| {})
    });
    for _ in 0..100 {
        if fs.held_count() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(fs.held_count(), 1, "first scan must hold the lock");

    let second = app.scan_blocking(&id, ScanScope::Full, &mut |_| {});
    assert!(
        matches!(second, Err(ServiceError::AlreadyScanning(_))),
        "second scan must be rejected, got {second:?}"
    );
    assert!(
        dir.path()
            .join("locks")
            .join(format!("{}.lock", id))
            .exists()
    );

    fs.release();
    first.join().expect("first thread").expect("first scan");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("lock must be released after the scan");
}

#[test]
fn service_scan_uses_injected_clock_for_finished_at() {
    let now = Timestamp::from_nanoseconds(1_800_000_000_000_000_000).expect("timestamp");
    let fs = MemFs::builder().dir("/w").file("/w/a", 100).build();
    let (app, store, _dir) = service_with_store(fs, AppConfig::default());
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let (current, _) = store.snapshots(&id).expect("snapshots").expect("snapshot");
    assert_eq!(current.started_at, now);
    assert_eq!(
        current.finished_at, now,
        "scan completion must use the injected clock"
    );
}

#[test]
fn service_failed_scan_records_attempt_at_injected_time() {
    let now = Timestamp::from_nanoseconds(1_800_000_000_000_000_000).expect("timestamp");
    let fs = MemFs::builder()
        .dir("/w")
        .file("/w/a.txt", 100)
        .fail_after(2)
        .build();
    let (app, store, _dir) = service_with_store(fs, AppConfig::default());
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("first scan");
    let second = app.scan_blocking(&id, ScanScope::Full, &mut |_| {});
    assert!(second.is_err(), "second scan must fail");
    let status = store.watch_status(&id).expect("watch status");
    assert_eq!(
        status.last_attempt_at,
        Some(now),
        "failed attempt must use the injected clock"
    );
}

#[test]
fn service_commit_failure_records_attempt_and_keeps_storage_error() {
    let fs = MemFs::builder().dir("/w").file("/w/a.txt", 100).build();
    let (app, store, dir) = service_with_store(fs, AppConfig::default());
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("first scan");
    // Fail the INSERT INTO scans of the next commit through a separate connection.
    let connection = rusqlite::Connection::open(dir.path().join("dirscope.db")).expect("db");
    connection
        .execute_batch(
            "CREATE TRIGGER fail_commit BEFORE INSERT ON scans
             BEGIN SELECT RAISE(ABORT, 'injected commit failure'); END;",
        )
        .expect("trigger");
    drop(connection);

    let error = app
        .scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect_err("commit must fail");
    assert!(
        matches!(error, ServiceError::Storage(_)),
        "the original storage error must survive: {error:?}"
    );
    let status = store.watch_status(&id).expect("watch status");
    assert_eq!(
        status.last_attempt_status,
        Some(ScanState::Failed),
        "commit failure must be recorded as a failed attempt"
    );
    assert!(
        status
            .last_attempt_message
            .as_deref()
            .is_some_and(|message| message.contains("injected commit failure")),
        "attempt message must explain the commit failure: {status:?}"
    );
}

#[test]
fn service_failed_scan_keeps_scan_error_when_attempt_recording_fails() {
    let fs = MemFs::builder()
        .dir("/w")
        .file("/w/a.txt", 100)
        .fail_after(2)
        .build();
    let (app, _store, dir) = service_with_store(fs, AppConfig::default());
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("first scan");
    let connection = rusqlite::Connection::open(dir.path().join("dirscope.db")).expect("db");
    connection
        .execute_batch(
            "CREATE TRIGGER fail_attempt BEFORE UPDATE ON watch_state
             BEGIN SELECT RAISE(ABORT, 'injected attempt failure'); END;",
        )
        .expect("trigger");
    drop(connection);

    let error = app
        .scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect_err("second scan must fail");
    assert!(
        matches!(error, ServiceError::Scan(_)),
        "record_attempt is best-effort; the scan error must survive: {error:?}"
    );
}

#[test]
fn service_error_kind_counts_cover_the_whole_snapshot() {
    let (app, store, _dir) =
        service_with_store(MemFs::builder().dir("/w").build(), AppConfig::default());
    let id = add(&app, "/w");
    let mut builder = ErrorListBuilder::default();
    for index in 0..25 {
        let kind = if index < 15 {
            EntryErrorKind::PermissionDenied
        } else {
            EntryErrorKind::Io
        };
        builder.push_at(&format!("/w/{index}"), kind, "denied");
    }
    let mut outcome = outcome_at(Timestamp::UNIX_EPOCH);
    outcome.errors = builder.into_list();
    store.commit_full_scan(&id, &outcome, 5).expect("seed");

    let page = app.errors(&id, 0, 10).expect("first page");
    assert_eq!(page.entries.len(), 10);
    assert_eq!(page.total, 25);
    let counted: u32 = page.by_kind.iter().map(|(_, count)| *count).sum();
    assert_eq!(
        counted, 25,
        "kind counts must cover the whole snapshot, not just this page"
    );
    let io = page
        .by_kind
        .iter()
        .find(|(kind, _)| *kind == EntryErrorKind::Io)
        .map(|(_, count)| *count)
        .unwrap_or(0);
    assert_eq!(io, 10, "a second-page-only category must be counted");
}

#[test]
fn service_stale_status_uses_configured_threshold() {
    let now = Timestamp::from_nanoseconds(1_800_000_000_000_000_000).expect("timestamp");
    let older = Timestamp::from_nanoseconds(now.as_nanoseconds() - 31 * 60 * 1_000_000_000)
        .expect("older timestamp");
    let mut config = AppConfig::default();
    config.display.stale_after = "30m".to_owned();
    let fs = MemFs::builder().dir("/w").file("/w/a", 100).build();
    let (app, store, _dir) = service_with_store(fs, config);
    let id = add(&app, "/w");
    store
        .commit_full_scan(&id, &outcome_at(older), 5)
        .expect("seed");

    let status = app.watch_details(&id, "").expect("details").status.display;
    assert_eq!(status, crate::domain::DisplayStatus::Stale);
}

#[test]
fn service_watch_details_exposes_retained_history_newest_first() {
    let (app, store, _dir) =
        service_with_store(MemFs::builder().dir("/w").build(), AppConfig::default());
    let id = add(&app, "/w");
    let mut ids = Vec::new();
    for (index, digest) in ["a", "a", "b", "b", "a", "b"].into_iter().enumerate() {
        let at =
            Timestamp::from_nanoseconds(1_000_000_000_i128 * index as i128).expect("timestamp");
        let mut scan = outcome_at(at);
        scan.config_digest = digest.to_owned();
        ids.push(store.commit_full_scan(&id, &scan, 5).expect("seed").scan_id);
    }
    let details = app.watch_details(&id, "").expect("details");
    assert_eq!(details.history.len(), 5);
    assert_eq!(
        details
            .history
            .iter()
            .map(|meta| meta.scan_id)
            .collect::<Vec<_>>(),
        ids[1..].iter().rev().copied().collect::<Vec<_>>(),
        "history is newest first and bounded by configured retain"
    );
    assert_eq!(details.history.first().expect("newest").config_digest, "b");
    assert_eq!(details.history.last().expect("oldest").config_digest, "a");
    assert_eq!(
        details.current.as_ref().map(|meta| meta.scan_id),
        Some(ids[5])
    );
    assert_eq!(
        details.previous.as_ref().map(|meta| meta.scan_id),
        Some(ids[4])
    );
}

#[test]
fn service_symlink_root_status_is_not_missing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let real = dir.path().join("real");
    std::fs::create_dir(&real).expect("real dir");
    std::fs::write(real.join("a.txt"), b"data").expect("file");
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&real, &link).expect("symlink");

    let paths = AppPaths::new(
        dir.path().join("config.toml"),
        dir.path().join("watchlist.toml"),
        dir.path().to_path_buf(),
    );
    let store = Arc::new(SqliteStore::open(&dir.path().join("link.db")).expect("store"));
    let app = AppService::with_dependencies(
        paths,
        AppConfig::default(),
        Vec::new(),
        store,
        Arc::new(crate::fs::real::RealFs),
        Arc::new(FixedClock::new(Timestamp::UNIX_EPOCH)),
    );
    let id = app
        .add_watch(link.to_str().expect("utf8 path"))
        .expect("add symlink watch")
        .id;
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("scan");

    let status = app.watch_details(&id, "").expect("details").status.display;
    assert_ne!(
        status,
        crate::domain::DisplayStatus::Missing,
        "a symlink root must be checked through its canonical path"
    );
}

#[test]
fn service_missing_watch_is_excluded_from_overview_totals() {
    let fs = MemFs::builder()
        .dir("/a")
        .file("/a/f", 100)
        .dir("/b")
        .file("/b/g", 200)
        .build();
    let (app, _dir) = service(fs.clone());
    let a = add(&app, "/a");
    let b = add(&app, "/b");
    app.scan_blocking(&a, ScanScope::Full, &mut |_| {})
        .expect("scan a");
    app.scan_blocking(&b, ScanScope::Full, &mut |_| {})
        .expect("scan b");
    let before = app.overview(SortKey::default()).aggregate.totals;
    assert_eq!(before.map(|t| t.logical_size), Some(300));

    fs.remove_path(std::path::Path::new("/b"));
    let after = app.overview(SortKey::default());
    let missing = after
        .watches
        .iter()
        .find(|view| view.watch.id == b)
        .expect("watch b");
    assert_eq!(
        missing.status.display,
        crate::domain::DisplayStatus::Missing
    );
    assert_eq!(
        after.aggregate.totals.map(|t| t.logical_size),
        Some(100),
        "a missing watch must not contribute to the aggregate"
    );
}

#[test]
fn service_root_read_failure_keeps_previous_snapshot() {
    // The first directory read succeeds; the second (root read) injects a permission error to simulate losing read permission afterwards.
    let fs = MemFs::builder()
        .dir("/w")
        .file("/w/a.txt", 100)
        .fail_after(2)
        .build();
    let (app, _dir) = service(fs);
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("first scan");
    let before = app.overview(SortKey::default()).watches[0].totals;
    assert!(before.is_some());

    let second = app.scan_blocking(&id, ScanScope::Full, &mut |_| {});
    assert!(
        matches!(
            second,
            Err(ServiceError::Scan(ScanFatalError::RootInaccessible(_)))
        ),
        "root read failure must be fatal, got {second:?}"
    );
    let after = app.overview(SortKey::default()).watches[0].totals;
    assert_eq!(
        after, before,
        "a failed scan must not overwrite the snapshot"
    );
}

#[test]
fn service_scan_persists_config_digest() {
    let fs = MemFs::builder().dir("/w").file("/w/a", 100).build();
    let (app, _dir) = service(fs);
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("scan");

    let details = app.watch_details(&id, "").expect("details");
    let digest = details.current.expect("current snapshot").config_digest;
    assert_eq!(
        digest.len(),
        16,
        "effective config digest must be persisted"
    );
    assert!(!digest.chars().all(|c| c == '0'));
}

#[test]
fn service_explorer_reads_snapshot_without_scanning() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/sub")
        .file("/w/sub/b.txt", 200)
        .build();
    let (app, _dir) = service(fs);
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("scan");

    let view = app.explorer(&id, "", SortKey::default()).expect("explorer");
    assert_eq!(view.children.len(), 1);
    assert_eq!(view.children[0].record.name, "sub");
    let child = app.explorer(&id, "sub", SortKey::default()).expect("child");
    assert_eq!(child.path, "sub");
    assert_eq!(child.watch.id, id);
}

#[test]
fn service_explorer_and_top_files_use_configured_count() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/sub")
        .sparse("/w/small", 50, 512)
        .sparse("/w/big", 100, 1024)
        .sparse("/w/sub/deep", 200, 2048)
        .build();
    let mut config = AppConfig::default();
    config.top_files.count = 1;
    let (app, _store, _dir) = service_with_store(fs, config);
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("scan");

    let view = app.explorer(&id, "", SortKey::default()).expect("explorer");
    assert_eq!(view.top_files.len(), 1);
    assert_eq!(view.top_files[0].name, "big");
    assert_eq!(view.top_files[0].logical_size, 100);

    let root_files = app.top_files(&id, "", 10).expect("top files");
    assert_eq!(
        root_files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        vec!["big"]
    );
    assert!(app.top_files(&id, "", 0).expect("empty limit").is_empty());
    let sub_files = app.top_files(&id, "sub", 10).expect("sub top files");
    assert_eq!(sub_files[0].name, "deep");

    let details = app.watch_details(&id, "sub").expect("details");
    assert_eq!(details.top_files_path, "sub");
    assert_eq!(details.top_files[0].name, "deep");
}

#[test]
fn service_explorer_falls_back_to_ancestor() {
    let fs = MemFs::builder().dir("/w").dir("/w/sub").build();
    let (app, _dir) = service(fs);
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let view = app
        .explorer(&id, "sub/missing/deep", SortKey::default())
        .expect("fallback");
    assert_eq!(view.path, "sub");
}

#[test]
fn service_errors_and_report() {
    let fs = MemFs::builder().dir("/w").denied("/w/secret").build();
    let (app, _dir) = service(fs);
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let errors = app.errors(&id, 0, 10).expect("errors");
    assert_eq!(errors.total, 1);
    let report = app.report(Some(&id), 2).expect("report");
    assert_eq!(report.watches.len(), 1);
    assert!(!report.watches[0].dirs.is_empty());
}

#[test]
fn service_running_scan_without_progress_is_running() {
    let fs = MemFs::builder().dir("/w").file("/w/a", 1).hold(1).build();
    let (app, _dir) = service(fs.clone());
    let id = add(&app, "/w");
    app.enqueue_scan(&id, ScanScope::Full).expect("enqueue");
    for _ in 0..100 {
        if fs.held_count() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(fs.held_count(), 1, "scan must be executing");

    let status = app.watch_details(&id, "").expect("details").status.display;
    assert_eq!(
        status,
        crate::domain::DisplayStatus::Running,
        "executing without a progress snapshot must not appear queued"
    );
    fs.release();
    app.shutdown(std::time::Duration::from_secs(1));
}

#[test]
fn service_enqueue_and_cancel() {
    let fs = MemFs::builder().dir("/w").file("/w/a", 1).build();
    let (app, _store, _dir) = service_with_fs_backend(Arc::new(fs));
    let id = add(&app, "/w");
    app.enqueue_scan(&id, ScanScope::Full).expect("enqueue");
    assert!(app.cancel(&id));
    app.shutdown(std::time::Duration::from_millis(100));
}

#[test]
fn service_enqueue_rejects_duplicate_scan() {
    let fs = MemFs::builder().dir("/w").file("/w/a", 1).hold(1).build();
    let (app, _dir) = service(fs.clone());
    let id = add(&app, "/w");
    app.enqueue_scan(&id, ScanScope::Full)
        .expect("first enqueue");
    // The coordinator registers the id at enqueue time; hold pauses the scan at the directory read, so a duplicate enqueue must be rejected.
    let second = app.enqueue_scan(&id, ScanScope::Full);
    assert!(
        matches!(second, Err(ServiceError::AlreadyScanning(_))),
        "second enqueue must be rejected, got {second:?}"
    );
    fs.release();
    app.shutdown(std::time::Duration::from_millis(100));
}

/// A store wrapper that commits a second snapshot right after the first `snapshots` read of a
/// view. A view built from several independent reads will mix snapshots; a view built inside one
/// `read_tx` will keep seeing the first snapshot because SQLite pins it on the first read.
struct TornReadStore {
    inner: Arc<dyn Store>,
    watch_id: WatchId,
    fired: AtomicBool,
    outcome: ScanOutcome,
}

impl TornReadStore {
    fn new(inner: Arc<dyn Store>, watch_id: WatchId, outcome: ScanOutcome) -> Self {
        Self {
            inner,
            watch_id,
            fired: AtomicBool::new(false),
            outcome,
        }
    }

    fn commit_once_on_first_read(&self) {
        if !self.fired.swap(true, Ordering::SeqCst) {
            let _ = self
                .inner
                .commit_full_scan(&self.watch_id, &self.outcome, 5);
        }
    }
}

impl ReadStore for TornReadStore {
    fn snapshots(
        &self,
        watch_id: &WatchId,
    ) -> Result<Option<(SnapshotMeta, Option<SnapshotMeta>)>, StorageError> {
        let result = self.inner.snapshots(watch_id);
        self.commit_once_on_first_read();
        result
    }

    fn snapshot_history(
        &self,
        watch_id: &WatchId,
        limit: u32,
    ) -> Result<Vec<SnapshotMeta>, StorageError> {
        self.inner.snapshot_history(watch_id, limit)
    }

    fn watch_status(&self, watch_id: &WatchId) -> Result<WatchStatusRecord, StorageError> {
        self.inner.watch_status(watch_id)
    }

    fn dir(&self, scan_id: i64, path: &str) -> Result<Option<DirRecord>, StorageError> {
        self.inner.dir(scan_id, path)
    }

    fn children(&self, scan_id: i64, parent_id: u64) -> Result<Vec<DirRecord>, StorageError> {
        self.inner.children(scan_id, parent_id)
    }

    fn errors(
        &self,
        scan_id: i64,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<ErrorEntry>, StorageError> {
        self.inner.errors(scan_id, offset, limit)
    }

    fn error_counts(&self, scan_id: i64) -> Result<Vec<(EntryErrorKind, u32)>, StorageError> {
        self.inner.error_counts(scan_id)
    }

    fn directories_up_to_depth(
        &self,
        scan_id: i64,
        max_depth: u32,
    ) -> Result<Vec<DirRecord>, StorageError> {
        self.inner.directories_up_to_depth(scan_id, max_depth)
    }

    fn top_files(
        &self,
        scan_id: i64,
        dir_id: u64,
        limit: usize,
    ) -> Result<Vec<TopFile>, StorageError> {
        self.inner.top_files(scan_id, dir_id, limit)
    }
}

impl Store for TornReadStore {
    fn commit_full_scan(
        &self,
        watch_id: &WatchId,
        outcome: &ScanOutcome,
        retain: u32,
    ) -> Result<SnapshotMeta, StorageError> {
        self.inner.commit_full_scan(watch_id, outcome, retain)
    }

    fn apply_subtree_refresh(
        &self,
        watch_id: &WatchId,
        outcome: &ScanOutcome,
    ) -> Result<SnapshotMeta, StorageError> {
        self.inner.apply_subtree_refresh(watch_id, outcome)
    }

    fn record_attempt(
        &self,
        watch_id: &WatchId,
        status: ScanState,
        message: Option<&str>,
        at: Timestamp,
    ) -> Result<(), StorageError> {
        self.inner.record_attempt(watch_id, status, message, at)
    }

    fn delete_watch_data(&self, watch_id: &WatchId) -> Result<(), StorageError> {
        self.inner.delete_watch_data(watch_id)
    }

    fn delete_scans_not_in(&self, watch_ids: &[WatchId]) -> Result<u64, StorageError> {
        self.inner.delete_scans_not_in(watch_ids)
    }

    fn reset(&self) -> Result<(), StorageError> {
        self.inner.reset()
    }

    fn integrity_check(&self) -> Result<(), StorageError> {
        self.inner.integrity_check()
    }

    fn read_tx(&self) -> Result<Box<dyn ReadStore + '_>, StorageError> {
        self.inner.read_tx()
    }
}

/// Wraps a filesystem so the first `read_dir` signals entry and waits for release.
struct GatedFs {
    inner: MemFs,
    entered: Arc<(Mutex<bool>, Condvar)>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

type Gate = Arc<(Mutex<bool>, Condvar)>;

impl GatedFs {
    fn new(inner: MemFs) -> (Self, Gate, Gate) {
        let entered = Arc::new((Mutex::new(false), Condvar::new()));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        (
            Self {
                inner,
                entered: Arc::clone(&entered),
                release: Arc::clone(&release),
            },
            entered,
            release,
        )
    }
}

impl FsBackend for GatedFs {
    fn stat_root(&self, path: &Path) -> Result<DeviceId, EntryError> {
        self.inner.stat_root(path)
    }

    fn stat_path(&self, path: &Path) -> Result<PathInfo, EntryError> {
        self.inner.stat_path(path)
    }

    fn stat_follow(&self, path: &Path) -> Result<FollowStat, EntryError> {
        self.inner.stat_follow(path)
    }

    fn read_dir(
        &self,
        dir: &Path,
    ) -> Result<Box<dyn Iterator<Item = Result<EntryStat, EntryError>> + Send>, EntryError> {
        {
            let (lock, cvar) = &*self.entered;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            *guard = true;
            cvar.notify_all();
        }
        let (lock, cvar) = &*self.release;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !*guard {
            guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
        self.inner.read_dir(dir)
    }

    fn canonicalize(&self, path: &Path) -> Result<PathBuf, std::io::Error> {
        self.inner.canonicalize(path)
    }

    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool {
        self.inner.same_device(a, b)
    }
}

fn wait_for_gate(gate: &Arc<(Mutex<bool>, Condvar)>) {
    let (lock, cvar) = &**gate;
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    while !*guard {
        guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
    }
}

fn open_gate(gate: &Arc<(Mutex<bool>, Condvar)>) {
    let (lock, cvar) = &**gate;
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    *guard = true;
    cvar.notify_all();
}

#[test]
fn blocking_scan_cancelled_before_commit_does_not_publish_snapshot() {
    let inner = MemFs::builder().dir("/w").file("/w/a", 100).build();
    let (fs, entered, release) = GatedFs::new(inner);
    let (app, store, _dir) = service_with_fs_backend(Arc::new(fs));
    let id = add(&app, "/w");
    app.enqueue_scan(&id, ScanScope::Full).expect("enqueue");
    wait_for_gate(&entered);
    // Cancel while the worker is reading: no snapshot may be published through this path.
    assert!(app.cancel(&id), "active scan must accept cancellation");
    open_gate(&release);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while store.snapshots(&id).expect("snapshots").is_some() && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        store.snapshots(&id).expect("snapshots").is_none(),
        "a cancelled scan must not publish a snapshot"
    );
    app.shutdown(std::time::Duration::from_millis(100));
}

#[test]
fn reset_during_blocking_scan_rejects_stale_commit() {
    let inner = MemFs::builder().dir("/w").file("/w/a", 100).build();
    let (fs, entered, release) = GatedFs::new(inner);
    let (app, store, _dir) = service_with_fs_backend(Arc::new(fs));
    let id = add(&app, "/w");
    let worker = app.clone();
    let worker_id = id.clone();
    let handle =
        std::thread::spawn(move || worker.scan_blocking(&worker_id, ScanScope::Full, &mut |_| {}));
    wait_for_gate(&entered);
    // Simulate the reset generation bump that a reset after the scan started performs.
    app.bump_generation();
    open_gate(&release);
    let result = handle.join().expect("scan thread");
    assert!(
        matches!(result, Err(ServiceError::Cancelled)),
        "stale scan must be rejected after reset: {result:?}"
    );
    assert!(store.snapshots(&id).expect("snapshots").is_none());
}

#[test]
fn service_reset_waits_for_in_flight_scan() {
    let fs = MemFs::builder().dir("/w").file("/w/a", 1).hold(1).build();
    let (app, _dir) = service(fs.clone());
    let id = add(&app, "/w");
    app.enqueue_scan(&id, ScanScope::Full).expect("enqueue");
    for _ in 0..100 {
        if fs.held_count() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(fs.held_count(), 1, "scan must be in flight");

    let reset_app = app.clone();
    let done = Arc::new(AtomicBool::new(false));
    let done_for_thread = Arc::clone(&done);
    let resetter = std::thread::spawn(move || {
        reset_app.reset_cache().expect("reset");
        done_for_thread.store(true, Ordering::SeqCst);
    });
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(
        !done.load(Ordering::SeqCst),
        "reset must wait for the in-flight scan"
    );

    fs.release();
    resetter.join().expect("reset thread");
    assert!(done.load(Ordering::SeqCst));
}

#[test]
fn service_reconcile_and_reset() {
    let dir = tempfile::tempdir().expect("temp dir");
    let paths = AppPaths::new(
        dir.path().join("config.toml"),
        dir.path().join("watchlist.toml"),
        dir.path().to_path_buf(),
    );
    let store = Arc::new(SqliteStore::open(&dir.path().join("db.sqlite")).expect("store"));
    let app = AppService::with_dependencies(
        paths,
        AppConfig::default(),
        Vec::new(),
        store.clone(),
        Arc::new(MemFs::builder().dir("/w").build()),
        Arc::new(FixedClock::new(Timestamp::UNIX_EPOCH)),
    );
    let ghost = WatchId::new();
    let outcome = crate::domain::ScanOutcome {
        scope: ScanScope::Full,
        status: ScanState::Complete,
        started_at: Timestamp::UNIX_EPOCH,
        finished_at: Timestamp::UNIX_EPOCH,
        dirs: vec![crate::domain::DirRecord {
            dir_id: 0,
            parent_id: None,
            name: String::new(),
            depth: 0,
            path: String::new(),
            own: crate::domain::DirOwn::default(),
            totals: crate::domain::DirTotals::default(),
            flags: 0,
            scanned_at: Timestamp::UNIX_EPOCH,
            top_files: Vec::new(),
        }],
        errors: crate::domain::ErrorList::default(),
        vanished: 0,
        hardlink_skipped: 0,
        hardlink_skipped_bytes: 0,
        allocated_is_estimate: false,
        config_digest: "d".to_owned(),
    };
    store.commit_full_scan(&ghost, &outcome, 5).expect("seed");
    assert_eq!(app.reconcile().expect("reconcile"), 1);
    store
        .commit_full_scan(&ghost, &outcome, 5)
        .expect("seed again");
    app.reset_cache().expect("reset");
    assert!(store.snapshots(&ghost).expect("snapshots").is_none());
}

#[test]
fn app_paths_resolve_reads_configured_data_dir_and_cli_overrides_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let config = dir.path().join("config.toml");
    let configured = dir.path().join("data-from-config");
    std::fs::write(
        &config,
        format!("[storage]\ndata_dir = {:?}\n", configured.to_string_lossy()),
    )
    .expect("write config");

    let overrides = super::RunOverrides {
        config: Some(config.clone()),
        ..super::RunOverrides::default()
    };
    let paths = super::AppPaths::resolve(&overrides).expect("resolve");
    assert_eq!(paths.config_file, config);
    assert_eq!(paths.data_dir, configured);
    assert_eq!(paths.watchlist_file, dir.path().join("watchlist.toml"));

    let cli_dir = dir.path().join("data-from-cli");
    let overrides = super::RunOverrides {
        config: Some(config),
        data_dir: Some(cli_dir.clone()),
        ..super::RunOverrides::default()
    };
    let paths = super::AppPaths::resolve(&overrides).expect("resolve with override");
    assert_eq!(paths.data_dir, cli_dir);
}

fn explorer_dir(
    dir_id: u64,
    parent_id: Option<u64>,
    name: &str,
    path: &str,
    logical: u64,
    allocated: u64,
    at: Timestamp,
) -> crate::domain::DirRecord {
    crate::domain::DirRecord {
        dir_id,
        parent_id,
        name: name.to_owned(),
        depth: if parent_id.is_some() { 1 } else { 0 },
        path: path.to_owned(),
        own: crate::domain::DirOwn::default(),
        totals: crate::domain::DirTotals {
            logical_size: logical,
            allocated_size: allocated,
            total_files: 1,
            total_dirs: if parent_id.is_some() { 1 } else { 2 },
            subtree_errors: 0,
        },
        flags: 0,
        scanned_at: at,
        top_files: Vec::new(),
    }
}

#[test]
fn service_explorer_percent_follows_configured_size_basis() {
    let now = Timestamp::from_nanoseconds(1_800_000_000_000_000_000).expect("timestamp");
    let mut config = AppConfig::default();
    config.display.size_basis = "allocated".to_owned();
    let fs = MemFs::builder().dir("/w").dir("/w/a").build();
    let (app, store, _dir) = service_with_store(fs, config);
    let id = add(&app, "/w");
    let outcome = crate::domain::ScanOutcome {
        scope: ScanScope::Full,
        status: ScanState::Complete,
        started_at: now,
        finished_at: now,
        dirs: vec![
            explorer_dir(0, None, "", "", 1000, 200, now),
            explorer_dir(1, Some(0), "a", "a", 900, 100, now),
        ],
        errors: crate::domain::ErrorList::default(),
        vanished: 0,
        hardlink_skipped: 0,
        hardlink_skipped_bytes: 0,
        allocated_is_estimate: false,
        config_digest: "d".to_owned(),
    };
    store.commit_full_scan(&id, &outcome, 5).expect("seed");

    let view = app.explorer(&id, "", SortKey::default()).expect("explorer");
    assert_eq!(view.children.len(), 1);
    assert_eq!(view.children[0].percent, Some(0.5));
    assert_eq!(view.own_bytes, 100);
    assert_eq!(view.own_percent, Some(0.5));
}

#[test]
fn service_explorer_percent_uses_logical_basis_when_configured() {
    let now = Timestamp::from_nanoseconds(1_800_000_000_000_000_000).expect("timestamp");
    let mut config = AppConfig::default();
    config.display.size_basis = "logical".to_owned();
    let fs = MemFs::builder().dir("/w").dir("/w/a").build();
    let (app, store, _dir) = service_with_store(fs, config);
    let id = add(&app, "/w");
    let outcome = crate::domain::ScanOutcome {
        scope: ScanScope::Full,
        status: ScanState::Complete,
        started_at: now,
        finished_at: now,
        dirs: vec![
            explorer_dir(0, None, "", "", 1000, 200, now),
            explorer_dir(1, Some(0), "a", "a", 900, 100, now),
        ],
        errors: crate::domain::ErrorList::default(),
        vanished: 0,
        hardlink_skipped: 0,
        hardlink_skipped_bytes: 0,
        allocated_is_estimate: false,
        config_digest: "d".to_owned(),
    };
    store.commit_full_scan(&id, &outcome, 5).expect("seed");

    let view = app.explorer(&id, "", SortKey::default()).expect("explorer");
    assert_eq!(view.children[0].percent, Some(0.9));
    assert_eq!(view.own_bytes, 100);
    assert_eq!(view.own_percent, Some(0.1));
}

#[test]
fn service_exposes_display_preferences_from_config() {
    let mut config = AppConfig::default();
    config.display.units = "decimal".to_owned();
    config.display.precision = 0;
    config.display.relative_time = false;
    config.display.stale_after = "30m".to_owned();
    config.display.color = "always".to_owned();
    let fs = MemFs::builder().dir("/w").build();
    let (app, _store, _dir) = service_with_store(fs, config);
    let prefs = app.display_preferences();
    assert_eq!(prefs.units, crate::config::format::Units::Decimal);
    assert_eq!(prefs.precision, 0);
    assert!(!prefs.relative_time);
    assert_eq!(prefs.stale_after, std::time::Duration::from_secs(30 * 60));
    assert_eq!(prefs.color, super::ColorMode::Always);
}

/// Assert I-1 through I-4 for every refreshed row.
fn assert_snapshot_invariants(rows: &[crate::domain::DirRecord]) {
    use std::collections::HashMap;

    let mut by_id = HashMap::new();
    for row in rows {
        assert!(
            by_id.insert(row.dir_id, row).is_none(),
            "I-3: duplicate dir_id {}",
            row.dir_id
        );
    }
    assert!(by_id.contains_key(&0), "I-3: root dir_id must be 0");
    assert_eq!(
        by_id.get(&0).expect("root").path,
        "",
        "I-4: root path is empty"
    );

    for row in rows {
        match row.parent_id {
            Some(parent_id) => {
                let parent = by_id
                    .get(&parent_id)
                    .unwrap_or_else(|| panic!("missing parent {parent_id}"));
                assert!(
                    parent_id < row.dir_id,
                    "I-2: parent {parent_id} must precede child {}",
                    row.dir_id
                );
                let expected_path = if parent.path.is_empty() {
                    row.name.clone()
                } else {
                    format!("{}/{}", parent.path, row.name)
                };
                assert_eq!(row.path, expected_path, "I-4: bad path for {}", row.dir_id);
            }
            None => assert_eq!(row.dir_id, 0, "only the root may be parentless"),
        }

        let children: u32 = rows
            .iter()
            .filter(|candidate| candidate.parent_id == Some(row.dir_id))
            .map(|candidate| candidate.totals.total_dirs)
            .sum();
        assert_eq!(
            row.totals.total_dirs,
            1 + children,
            "I-1: bad total_dirs for path {}",
            row.path
        );
    }
}

#[test]
fn service_subtree_refresh_keeps_snapshot_invariants() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .file("/w/a/f2", 100)
        .dir("/w/a/x")
        .file("/w/a/x/f", 200)
        .dir("/w/b")
        .file("/w/b/g", 300)
        .build();
    let (app, store, _dir) = service_with_store(fs.clone(), AppConfig::default());
    let id = add(&app, "/w");

    let full = app
        .scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("full scan");
    assert_eq!(full.totals.logical_size, 600);
    assert_eq!(full.totals.total_files, 3);
    assert_eq!(full.totals.total_dirs, 4);
    let (before, _) = store.snapshots(&id).expect("snapshots").expect("current");

    let subtree = ScanScope::Subtree {
        path: "a".to_owned(),
    };
    let refreshed = app
        .scan_blocking(&id, subtree.clone(), &mut |_| {})
        .expect("subtree refresh");
    assert_eq!(refreshed.scope, subtree);
    assert_eq!(refreshed.status, ScanState::Complete);

    let (after, _) = store.snapshots(&id).expect("snapshots").expect("current");
    assert_eq!(
        after.scan_id, before.scan_id,
        "refresh must reuse the snapshot"
    );
    assert_eq!(
        after.totals, before.totals,
        "subtree refresh must not grow the root totals"
    );
    assert_eq!(after.partial_refresh_count, 1);

    let rows = store
        .directories_up_to_depth(after.scan_id, u32::MAX)
        .expect("all dirs");
    assert_snapshot_invariants(&rows);
    assert_eq!(rows.iter().filter(|row| row.path == "a").count(), 1);
    let nested = rows
        .iter()
        .find(|row| row.path == "a/x")
        .expect("a/x directory");
    assert_eq!(nested.own.direct_files, 1, "a/x keeps its file");
    assert!(
        !rows.iter().any(|row| row.path == "a/x/f"),
        "files are not dirs"
    );
    assert_eq!(rows.iter().filter(|row| row.path == "b").count(), 1);
    let children = store.children(after.scan_id, 0).expect("root children");
    assert_eq!(children.len(), 2);

    // The subtree root is inaccessible: the engine returns RootInaccessible, and the service falls back to a full scan and reports the scope accurately.
    fs.remove_path(Path::new("/w/a"));
    let fallback = app
        .scan_blocking(&id, subtree, &mut |_| {})
        .expect("fallback full scan");
    assert_eq!(
        fallback.scope,
        ScanScope::Full,
        "inaccessible subtree root must fall back to Full"
    );
    assert_eq!(fallback.totals.logical_size, 300);

    let (after_fallback, _) = store.snapshots(&id).expect("snapshots").expect("current");
    assert_eq!(after_fallback.totals.logical_size, 300);
    assert_eq!(after_fallback.totals.total_files, 1);
    assert_eq!(after_fallback.totals.total_dirs, 2);
    let rows = store
        .directories_up_to_depth(after_fallback.scan_id, u32::MAX)
        .expect("all dirs after fallback");
    assert!(
        !rows
            .iter()
            .any(|row| row.path == "a" || row.path.starts_with("a/")),
        "the vanished subtree must disappear from the snapshot"
    );
    assert_snapshot_invariants(&rows);
}

#[test]
fn service_subtree_refresh_records_incomplete_status_and_errors() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .denied("/w/a/secret")
        .dir("/w/b")
        .file("/w/b/g", 200)
        .build();
    let (app, store, _dir) = service_with_store(fs, AppConfig::default());
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("full scan");

    let refreshed = app
        .scan_blocking(
            &id,
            ScanScope::Subtree {
                path: "a".to_owned(),
            },
            &mut |_| {},
        )
        .expect("subtree refresh");
    assert_eq!(refreshed.status, ScanState::Incomplete);
    assert!(refreshed.errors_total > 0);

    let (current, _) = store.snapshots(&id).expect("snapshots").expect("current");
    assert_eq!(current.status, ScanState::Incomplete);
    assert!(current.errors_total > 0);
    let page = app.errors(&id, 0, 10).expect("errors");
    assert_eq!(page.total, current.errors_total);
    assert!(
        page.entries
            .iter()
            .any(|entry| entry.path == "a/secret" && entry.message.contains("permission denied")),
        "error details must be readable: {page:?}"
    );
}

#[test]
fn service_subtree_refresh_falls_back_when_path_not_in_snapshot() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/kept")
        .file("/w/kept/f", 50)
        .dir("/w/late")
        .file("/w/late/g", 70)
        .build();
    let mut config = AppConfig::default();
    config.exclude.patterns = vec!["late".to_owned()];
    let (app, store, _dir) = service_with_store(fs, config);
    let id = add(&app, "/w");

    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("full scan");
    let (before, _) = store.snapshots(&id).expect("snapshots").expect("current");
    assert_eq!(before.totals.logical_size, 50);
    assert!(
        store
            .dir(before.scan_id, "late")
            .expect("late dir")
            .is_none()
    );

    let summary = app
        .scan_blocking(
            &id,
            ScanScope::Subtree {
                path: "late".to_owned(),
            },
            &mut |_| {},
        )
        .expect("fallback full scan");
    assert_eq!(
        summary.scope,
        ScanScope::Full,
        "a path outside the snapshot must trigger a full fallback"
    );
    let (after, _) = store.snapshots(&id).expect("snapshots").expect("current");
    assert_eq!(after.totals.logical_size, 50);
}

#[test]
fn overview_cells_come_from_one_snapshot_when_a_commit_interleaves() {
    let now = Timestamp::from_nanoseconds(1_800_000_000_000_000_000).expect("timestamp");
    let fs = MemFs::builder().dir("/w").file("/w/a", 100).build();
    let dir = tempfile::tempdir().expect("temp dir");
    let paths = AppPaths::new(
        dir.path().join("config.toml"),
        dir.path().join("watchlist.toml"),
        dir.path().to_path_buf(),
    );
    let clock = Arc::new(FixedClock::new(now));
    let real_store: Arc<dyn Store> =
        Arc::new(SqliteStore::open(&dir.path().join("dirscope.db")).expect("store"));
    let mut config = AppConfig::default();
    config.history.retain = 5;
    let app = AppService::with_dependencies(
        paths,
        config,
        Vec::new(),
        Arc::clone(&real_store),
        Arc::new(fs),
        clock,
    );
    let id = add(&app, "/w");
    app.scan_blocking(&id, ScanScope::Full, &mut |_| {})
        .expect("first scan");

    // Replace the store with one that commits a newer snapshot immediately after the first read.
    // A view assembled from independent reads sees `data_from` at scan 2 but `scanned_at`/`totals`
    // at scan 1; inside one read transaction every cell stays at scan 1.
    let mut second = outcome_at(now);
    second.dirs[0].totals.logical_size = 777;
    let torn = Arc::new(TornReadStore::new(
        Arc::clone(&real_store),
        id.clone(),
        second,
    ));
    let torn_app = AppService::with_dependencies(
        AppPaths::new(
            dir.path().join("config.toml"),
            dir.path().join("watchlist.toml"),
            dir.path().to_path_buf(),
        ),
        AppConfig::default(),
        vec![
            app.watches()
                .into_iter()
                .find(|w| w.id == id)
                .expect("watch"),
        ],
        torn,
        Arc::new(MemFs::builder().dir("/w").file("/w/a", 100).build()),
        Arc::new(FixedClock::new(now)),
    );

    let overview = torn_app.overview(super::SortKey::NameAsc);
    let view = overview
        .watches
        .iter()
        .find(|v| v.watch.id == id)
        .expect("view");
    let data_from = view.status.data_from.as_ref().expect("data_from");
    assert_eq!(
        view.totals.map(|t| t.logical_size),
        Some(100),
        "totals must come from the first snapshot"
    );
    assert_eq!(
        data_from.totals.logical_size, 100,
        "status data_from must come from the same first snapshot, not the interleaved commit"
    );
}

#[test]
fn privacy_hint_matches_known_macos_paths() {
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
    let expected = cfg!(target_os = "macos");
    assert_eq!(
        super::is_known_privacy_protected_path(
            EntryErrorKind::PermissionDenied,
            &home.join("Desktop/subdir")
        ),
        expected
    );
    assert_eq!(
        super::is_known_privacy_protected_path(
            EntryErrorKind::PermissionDenied,
            &home.join("Library/Mail")
        ),
        expected
    );
    assert!(!super::is_known_privacy_protected_path(
        EntryErrorKind::PermissionDenied,
        &home.join("DesktopBackup")
    ));
    assert!(!super::is_known_privacy_protected_path(
        EntryErrorKind::Io,
        &home.join("Documents")
    ));
}
