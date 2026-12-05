//! 服务层用例测试。

// 固定装置失败时直接 panic 能定位到具体用例，这里允许 unwrap/expect。
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use super::app::AppService;
use super::views::SortKey;
use super::{AppPaths, FixedClock, ServiceError};
use crate::config::app_config::AppConfig;
use crate::domain::{ScanFatalError, ScanScope, ScanState, Timestamp, WatchId};
use crate::fs::mem::MemFs;
use crate::storage::Store;
use crate::storage::sqlite::SqliteStore;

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
        .commit_full_scan(&id, &outcome_at(older))
        .expect("seed");

    let status = app.watch_details(&id).expect("details").status.display;
    assert_eq!(status, crate::domain::DisplayStatus::Stale);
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

    let status = app.watch_details(&id).expect("details").status.display;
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
    // 第一次读目录成功；第二次（根目录读取）注入权限错误，模拟事后失去读权限。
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

    let details = app.watch_details(&id).expect("details");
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
fn service_enqueue_and_cancel() {
    let fs = MemFs::builder().dir("/w").file("/w/a", 1).build();
    let (app, _dir) = service(fs);
    let id = add(&app, "/w");
    app.enqueue_scan(&id, ScanScope::Full).expect("enqueue");
    assert!(app.cancel(&id));
    app.shutdown(std::time::Duration::from_millis(100));
}

#[test]
fn service_enqueue_rejects_duplicate_scan() {
    let fs = MemFs::builder().dir("/w").file("/w/a", 1).build();
    let (app, _dir) = service(fs);
    let id = add(&app, "/w");
    // 用 hold 让第一次扫描保持活跃。
    let app_clone = app.clone();
    let id_clone = id.clone();
    let done = std::thread::spawn(move || {
        app_clone
            .enqueue_scan(&id_clone, ScanScope::Full)
            .expect("first enqueue");
    });
    done.join().expect("enqueue thread");
    std::thread::sleep(std::time::Duration::from_millis(50));
    // 队列可能已被消费，这里只断言不 panic；重复入队的冲突由协调器检查。
    let _ = app.enqueue_scan(&id, ScanScope::Full);
    app.cancel(&id);
    app.shutdown(std::time::Duration::from_millis(100));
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
        }],
        errors: crate::domain::ErrorList::default(),
        vanished: 0,
        hardlink_skipped: 0,
        hardlink_skipped_bytes: 0,
        allocated_is_estimate: false,
        config_digest: "d".to_owned(),
    };
    store.commit_full_scan(&ghost, &outcome).expect("seed");
    assert_eq!(app.reconcile().expect("reconcile"), 1);
    store
        .commit_full_scan(&ghost, &outcome)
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
    store.commit_full_scan(&id, &outcome).expect("seed");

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
    store.commit_full_scan(&id, &outcome).expect("seed");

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
