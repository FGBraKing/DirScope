//! Component tests for the scan engine.
// Panicking directly when fixtures fail identifies the specific case, so unwrap/expect are allowed here.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::ScanEngine;
use super::policy::{ScanPolicy, build_exclude};
use crate::domain::{
    CancelToken, ProgressSnapshot, ScanFatalError, ScanScope, ScanState, Timestamp,
};
use crate::fs::mem::MemFs;
use crate::fs::{DeviceId, EntryError, EntryStat, FollowStat, FsBackend, PathInfo};

fn run(fs: MemFs, root: &str, scope: ScanScope, policy: ScanPolicy) -> crate::domain::ScanOutcome {
    run_with_jobs(fs, root, scope, policy, 1)
}

fn run_with_jobs(
    fs: MemFs,
    root: &str,
    scope: ScanScope,
    policy: ScanPolicy,
    jobs: usize,
) -> crate::domain::ScanOutcome {
    let mut engine = ScanEngine::new(Arc::new(fs), policy);
    if jobs > 1 {
        engine = engine.with_jobs(jobs);
    }
    engine
        .run(
            Path::new(root),
            scope,
            &CancelToken::new(),
            Timestamp::UNIX_EPOCH,
            None,
            &|_| {},
        )
        .expect("scan should finish")
}

fn dir_at<'a>(outcome: &'a crate::domain::ScanOutcome, path: &str) -> &'a crate::domain::DirRecord {
    outcome
        .dirs
        .iter()
        .find(|dir| dir.path == path)
        .unwrap_or_else(|| panic!("missing directory {path}"))
}

#[derive(Clone)]
struct SlowFs {
    inner: MemFs,
    delay: Duration,
}

impl FsBackend for SlowFs {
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
        let iter = self.inner.read_dir(dir)?;
        let delay = self.delay;
        Ok(Box::new(iter.inspect(move |_| {
            std::thread::sleep(delay);
        })))
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        self.inner.canonicalize(path)
    }

    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool {
        self.inner.same_device(a, b)
    }
}

struct ExhaustedFs {
    inner: MemFs,
    spent: Arc<AtomicBool>,
    forever: bool,
}

impl FsBackend for ExhaustedFs {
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
        if self.forever || !self.spent.swap(true, Ordering::SeqCst) {
            return Err(EntryError::new(
                crate::domain::EntryErrorKind::ResourceExhausted,
                "too many open files",
            ));
        }
        self.inner.read_dir(dir)
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        self.inner.canonicalize(path)
    }

    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool {
        self.inner.same_device(a, b)
    }
}

/// Filesystem wrapper that reports `st_blocks = None` for every file, to exercise the fallback byte basis.
struct UnknownBlocksFs {
    inner: MemFs,
}

impl FsBackend for UnknownBlocksFs {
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
        let iter = self.inner.read_dir(dir)?;
        Ok(Box::new(iter.map(|item| {
            item.map(|mut stat| {
                stat.blocks = None;
                stat
            })
        })))
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        self.inner.canonicalize(path)
    }

    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool {
        self.inner.same_device(a, b)
    }
}

#[test]
fn walk_state_merge_saturates_extreme_counters() {
    use super::WalkState;
    let base = WalkState {
        vanished: u64::MAX,
        hardlink_skipped: u64::MAX,
        hardlink_skipped_bytes: u64::MAX,
        ..WalkState::default()
    };
    let extra = WalkState {
        vanished: 1,
        hardlink_skipped: 1,
        hardlink_skipped_bytes: 1,
        ..WalkState::default()
    };
    let mut merged = base;
    merged.merge(extra);
    assert_eq!(merged.vanished, u64::MAX);
    assert_eq!(merged.hardlink_skipped, u64::MAX);
    assert_eq!(merged.hardlink_skipped_bytes, u64::MAX);
}

#[test]
fn progress_bytes_match_stat_size_when_blocks_are_unknown() {
    let fs = UnknownBlocksFs {
        inner: MemFs::builder().dir("/w").file("/w/a.txt", 513).build(),
    };
    let snapshots: Arc<Mutex<Vec<ProgressSnapshot>>> = Arc::new(Mutex::new(Vec::new()));
    let collected = Arc::clone(&snapshots);
    let engine = ScanEngine::new(Arc::new(fs), ScanPolicy::default());
    engine
        .run(
            Path::new("/w"),
            ScanScope::Full,
            &CancelToken::new(),
            Timestamp::UNIX_EPOCH,
            None,
            &|snapshot| collected.lock().expect("lock").push(snapshot),
        )
        .expect("scan should finish");
    let snapshots = snapshots.lock().expect("lock");
    assert!(!snapshots.is_empty(), "progress must be emitted");
    assert_eq!(
        snapshots.last().expect("progress").bytes,
        513,
        "progress bytes must use stat.size when st_blocks is unavailable, never 512x"
    );
}

#[test]
fn scan_retries_resource_exhaustion_before_failing() {
    let fs = ExhaustedFs {
        inner: MemFs::builder().dir("/w").file("/w/a", 1).build(),
        spent: Arc::new(AtomicBool::new(false)),
        forever: false,
    };
    let engine = ScanEngine::new(Arc::new(fs), ScanPolicy::default());
    let outcome = engine
        .run(
            Path::new("/w"),
            ScanScope::Full,
            &CancelToken::new(),
            Timestamp::UNIX_EPOCH,
            None,
            &|_| {},
        )
        .expect("resource exhaustion must be retried");
    assert_eq!(outcome.status, ScanState::Complete);
    assert_eq!(outcome.dirs[0].own.direct_files, 1);
}

#[test]
fn scan_fails_after_retries_are_exhausted() {
    let fs = ExhaustedFs {
        inner: MemFs::builder().dir("/w").file("/w/a", 1).build(),
        spent: Arc::new(AtomicBool::new(false)),
        forever: true,
    };
    let engine = ScanEngine::new(Arc::new(fs), ScanPolicy::default());
    let result = engine.run(
        Path::new("/w"),
        ScanScope::Full,
        &CancelToken::new(),
        Timestamp::UNIX_EPOCH,
        None,
        &|_| {},
    );
    assert!(
        matches!(&result, Err(ScanFatalError::Internal(message)) if message.contains("resource exhausted")),
        "repeated resource exhaustion must abort the scan: {result:?}"
    );
}

#[test]
fn scan_emits_progress_inside_a_wide_directory() {
    let mut builder = MemFs::builder().dir("/w");
    for index in 0..600 {
        builder = builder.file(&format!("/w/f{index}"), 1);
    }
    let fs = SlowFs {
        inner: builder.build(),
        delay: Duration::from_millis(1),
    };
    let progress = std::cell::RefCell::new(Vec::new());
    let engine = ScanEngine::new(Arc::new(fs), ScanPolicy::default());
    engine
        .run(
            Path::new("/w"),
            ScanScope::Full,
            &CancelToken::new(),
            Timestamp::UNIX_EPOCH,
            None,
            &|snapshot| progress.borrow_mut().push(snapshot),
        )
        .expect("scan should finish");
    let count = progress.borrow().len();
    assert!(
        count > 1,
        "a wide directory must emit progress while traversing, got {count} event(s)"
    );
}

#[test]
fn scan_traverse_counts_files_and_dirs() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .dir("/w/a/b")
        .file("/w/a/f1.txt", 100)
        .file("/w/a/b/f2.txt", 200)
        .build();
    let outcome = run(fs, "/w", ScanScope::Full, ScanPolicy::default());
    assert_eq!(outcome.status, ScanState::Complete);
    assert_eq!(outcome.dirs.len(), 3);
    let root = &outcome.dirs[0];
    assert_eq!(root.own.direct_files, 0);
    assert_eq!(root.own.direct_dirs, 1);
    let a = outcome.dirs.iter().find(|d| d.path == "a").expect("node a");
    assert_eq!(a.own.direct_files, 1);
    assert_eq!(a.own.direct_dirs, 1);
    assert_eq!(a.own.logical_size, 100);
}

#[test]
fn scan_empty_dir_has_only_root() {
    let fs = MemFs::builder().dir("/w").build();
    let outcome = run(fs, "/w", ScanScope::Full, ScanPolicy::default());
    assert_eq!(outcome.dirs.len(), 1);
    assert_eq!(outcome.dirs[0].own.direct_files, 0);
    assert_eq!(outcome.status, ScanState::Complete);
}

#[test]
fn scan_hidden_included_and_excluded() {
    let fs = MemFs::builder()
        .dir("/w")
        .file("/w/.hidden", 10)
        .file("/w/visible", 20)
        .build();

    let excluded_policy = ScanPolicy {
        include_hidden: false,
        ..ScanPolicy::default()
    };
    let excluded = run(fs.clone(), "/w", ScanScope::Full, excluded_policy);
    assert_eq!(excluded.dirs[0].own.direct_files, 1);

    // The default policy matches the product default: hidden files are counted.
    let included = run(fs, "/w", ScanScope::Full, ScanPolicy::default());
    assert_eq!(included.dirs[0].own.direct_files, 2);
}

#[test]
fn scan_exclude_dir_prunes_and_file_skips() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/node_modules")
        .file("/w/node_modules/lib.js", 500)
        .file("/w/skip.tmp", 30)
        .file("/w/keep.txt", 40)
        .build();
    let policy = ScanPolicy {
        exclude: build_exclude(&["node_modules".to_owned(), "*.tmp".to_owned()], true)
            .expect("valid patterns"),
        ..ScanPolicy::default()
    };
    let outcome = run(fs, "/w", ScanScope::Full, policy);
    assert!(!outcome.dirs.iter().any(|d| d.path == "node_modules"));
    assert_eq!(outcome.dirs[0].own.direct_files, 1);
    assert_eq!(outcome.dirs[0].own.excluded, 2);
}

#[test]
fn scan_directory_inode_overhead_is_optional() {
    let dir = tempfile::tempdir().expect("temp dir");
    let child = dir.path().join("child");
    std::fs::create_dir(&child).expect("child dir");
    let child_size = std::fs::symlink_metadata(&child).expect("metadata").len();

    let scan = |count: bool| {
        let policy = ScanPolicy {
            count_dir_overhead: count,
            ..ScanPolicy::default()
        };
        let engine = ScanEngine::new(Arc::new(crate::fs::real::RealFs), policy);
        engine
            .run(
                dir.path(),
                ScanScope::Full,
                &CancelToken::new(),
                Timestamp::UNIX_EPOCH,
                None,
                &|_| {},
            )
            .expect("scan")
    };
    let without = scan(false);
    let with = scan(true);
    assert_eq!(
        with.dirs[0].own.logical_size - without.dirs[0].own.logical_size,
        child_size,
        "the child directory inode size must be charged to the parent only when enabled"
    );
}

#[test]
fn scan_root_depth_is_zero() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .file("/w/a/f", 1)
        .build();
    let outcome = run(fs, "/w", ScanScope::Full, ScanPolicy::default());
    assert_eq!(outcome.dirs[0].depth, 0);
    let child = outcome.dirs.iter().find(|d| d.path == "a").expect("child");
    assert_eq!(child.depth, 1);
}

#[test]
fn scan_exclude_matches_nested_entries() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .dir("/w/a/node_modules")
        .file("/w/a/node_modules/lib.js", 500)
        .file("/w/a/deep.pyc", 30)
        .file("/w/keep.txt", 40)
        .build();
    let policy = ScanPolicy {
        exclude: build_exclude(&["node_modules".to_owned(), "*.pyc".to_owned()], true)
            .expect("valid patterns"),
        ..ScanPolicy::default()
    };
    let outcome = run(fs, "/w", ScanScope::Full, policy);
    assert!(
        !outcome.dirs.iter().any(|d| d.path.contains("node_modules")),
        "nested node_modules must be pruned"
    );
    assert_eq!(outcome.dirs[0].own.direct_files, 1, "keep.txt only");
    let excluded: u32 = outcome.dirs.iter().map(|d| d.own.excluded).sum();
    assert_eq!(excluded, 2);
}

#[test]
fn scan_permission_denied_marks_inaccessible() {
    let fs = MemFs::builder().dir("/w").denied("/w/secret").build();
    let outcome = run(fs, "/w", ScanScope::Full, ScanPolicy::default());
    assert_eq!(outcome.status, ScanState::Incomplete);
    let secret = outcome
        .dirs
        .iter()
        .find(|d| d.path == "secret")
        .expect("node");
    assert_ne!(secret.flags & crate::domain::dir_flags::INACCESSIBLE, 0);
    assert_eq!(secret.own.errors_here, 1);
    assert_eq!(outcome.errors.total, 1);
}

#[test]
fn scan_root_inaccessible_returns_fatal() {
    let fs = MemFs::builder().dir("/w").build();
    let engine = ScanEngine::new(Arc::new(fs), ScanPolicy::default());
    let result = engine.run(
        Path::new("/missing"),
        ScanScope::Full,
        &CancelToken::new(),
        Timestamp::UNIX_EPOCH,
        None,
        &|_| {},
    );
    assert!(matches!(result, Err(ScanFatalError::RootInaccessible(_))));
}

#[test]
fn scan_cancel_before_start_returns_cancelled() {
    let fs = MemFs::builder().dir("/w").file("/w/a", 1).build();
    let token = CancelToken::new();
    token.cancel();
    let engine = ScanEngine::new(Arc::new(fs), ScanPolicy::default());
    let result = engine.run(
        Path::new("/w"),
        ScanScope::Full,
        &token,
        Timestamp::UNIX_EPOCH,
        None,
        &|_| {},
    );
    assert!(matches!(result, Err(ScanFatalError::Cancelled)));
}

#[test]
fn scan_hardlink_dedupe_counts_once() {
    let fs = MemFs::builder()
        .dir("/w")
        .hardlink("/w/h1", "/w/h2", 500)
        .build();
    let outcome = run(fs, "/w", ScanScope::Full, ScanPolicy::default());
    assert_eq!(outcome.dirs[0].own.direct_files, 2);
    assert_eq!(outcome.dirs[0].own.logical_size, 500);
    assert_eq!(outcome.hardlink_skipped, 1);
    assert_eq!(outcome.hardlink_skipped_bytes, 500);
}

#[test]
fn scan_hardlink_dedupe_disabled_counts_twice() {
    let fs = MemFs::builder()
        .dir("/w")
        .hardlink("/w/h1", "/w/h2", 500)
        .build();
    let policy = ScanPolicy {
        dedupe_hardlinks: false,
        ..ScanPolicy::default()
    };
    let outcome = run(fs, "/w", ScanScope::Full, policy);
    assert_eq!(outcome.dirs[0].own.logical_size, 1000);
    assert_eq!(outcome.hardlink_skipped, 0);
}

#[test]
fn scan_sparse_file_uses_allocated_blocks() {
    let fs = MemFs::builder()
        .dir("/w")
        .sparse("/w/big", 1 << 30, 4096)
        .build();
    let outcome = run(fs, "/w", ScanScope::Full, ScanPolicy::default());
    assert_eq!(outcome.dirs[0].own.logical_size, 1 << 30);
    assert_eq!(outcome.dirs[0].own.allocated_size, 4096);
}

#[test]
fn scan_top_files_are_bounded_sorted_and_per_directory() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/sub")
        .sparse("/w/z", 30, 512)
        .sparse("/w/a", 40, 512)
        .sparse("/w/big", 100, 1024)
        .sparse("/w/huge", 200, 2048)
        .sparse("/w/sub/deep", 300, 4096)
        .build();
    let policy = ScanPolicy {
        top_files: 3,
        ..ScanPolicy::default()
    };
    let outcome = run(fs, "/w", ScanScope::Full, policy);
    let root = &outcome.dirs[0];
    let names: Vec<_> = root
        .top_files
        .iter()
        .map(|file| file.name.as_str())
        .collect();
    assert_eq!(names, vec!["huge", "big", "a"]);
    assert_eq!(root.top_files[0].allocated_size, 2048);
    assert_eq!(root.top_files[0].logical_size, 200);
    let sub = outcome
        .dirs
        .iter()
        .find(|dir| dir.path == "sub")
        .expect("sub");
    assert_eq!(sub.top_files.len(), 1);
    assert_eq!(sub.top_files[0].name, "deep");
    assert_eq!(sub.top_files[0].logical_size, 300);
}

#[test]
fn scan_top_files_zero_disables_candidates() {
    let fs = MemFs::builder()
        .dir("/w")
        .sparse("/w/a", 40, 512)
        .sparse("/w/b", 100, 1024)
        .build();
    let policy = ScanPolicy {
        top_files: 0,
        ..ScanPolicy::default()
    };
    let outcome = run(fs, "/w", ScanScope::Full, policy);
    assert_eq!(outcome.dirs[0].own.direct_files, 2);
    assert!(outcome.dirs[0].top_files.is_empty());
}

#[test]
fn scan_top_files_dedupe_hardlinks_independently() {
    let fs = MemFs::builder()
        .dir("/w")
        .hardlink("/w/h1", "/w/h2", 500)
        .build();
    let outcome = run(fs, "/w", ScanScope::Full, ScanPolicy::default());
    assert_eq!(outcome.dirs[0].top_files.len(), 1);
    assert_eq!(outcome.dirs[0].top_files[0].name, "h1");
}

#[test]
fn scan_top_files_parallel_matches_serial_with_cross_directory_hardlinks() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .dir("/w/b")
        .hardlink("/w/a/h", "/w/b/h", 500)
        .sparse("/w/a/plain", 1, 512)
        .build();
    let scan = |jobs: usize| {
        let mut engine = ScanEngine::new(Arc::new(fs.clone()), ScanPolicy::default());
        if jobs > 1 {
            engine = engine.with_jobs(jobs);
        }
        engine
            .run(
                Path::new("/w"),
                ScanScope::Full,
                &CancelToken::new(),
                Timestamp::UNIX_EPOCH,
                None,
                &|_| {},
            )
            .expect("scan should finish")
    };
    assert_eq!(normalize(scan(1)), normalize(scan(4)));
    let outcome = scan(1);
    let a = outcome.dirs.iter().find(|dir| dir.path == "a").expect("a");
    let b = outcome.dirs.iter().find(|dir| dir.path == "b").expect("b");
    assert_eq!(
        a.top_files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        vec!["h", "plain"]
    );
    assert!(b.top_files.is_empty());
}

#[test]
fn scan_mount_skipped_when_same_filesystem() {
    let fs = MemFs::builder()
        .dir("/w")
        .mount("/w/mnt", crate::fs::DeviceId(2))
        .file("/w/mnt/f", 1000)
        .build();
    let outcome = run(fs, "/w", ScanScope::Full, ScanPolicy::default());
    assert_eq!(outcome.dirs[0].own.direct_dirs, 1);
    let mount = outcome.dirs.iter().find(|d| d.path == "mnt").expect("mnt");
    assert_ne!(mount.flags & crate::domain::dir_flags::MOUNT_SKIPPED, 0);
    assert!(!outcome.dirs.iter().any(|d| d.path == "mnt/f"));
}

#[test]
fn serial_and_parallel_mount_skipping_agree() {
    let build = || {
        MemFs::builder()
            .dir("/w")
            .mount("/w/mnt", crate::fs::DeviceId(2))
            .file("/w/mnt/f", 1000)
            .build()
    };
    for jobs in [1, 4] {
        let outcome = run_with_jobs(build(), "/w", ScanScope::Full, ScanPolicy::default(), jobs);
        let mount = outcome
            .dirs
            .iter()
            .find(|dir| dir.path == "mnt")
            .unwrap_or_else(|| panic!("missing mount node with jobs={jobs}"));
        assert_eq!(mount.own.direct_files, 0, "jobs={jobs}");
        assert_eq!(mount.own.logical_size, 0, "jobs={jobs}");
        assert!(!outcome.dirs.iter().any(|dir| dir.path == "mnt/f"));
    }
}

/// Filesystem that panics while reading one directory, to check worker failure isolation.
#[derive(Clone)]
struct PanicFs {
    inner: MemFs,
    panic_at: PathBuf,
}

impl FsBackend for PanicFs {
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
        if dir == self.panic_at {
            panic!("injected worker panic");
        }
        self.inner.read_dir(dir)
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        self.inner.canonicalize(path)
    }

    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool {
        self.inner.same_device(a, b)
    }
}

#[test]
fn worker_panic_fails_scan_within_bounded_time() {
    let mut builder = MemFs::builder().dir("/w");
    for index in 0..12 {
        builder = builder.dir(&format!("/w/child-{index:02}"));
    }
    let fs = PanicFs {
        inner: builder.build(),
        panic_at: PathBuf::from("/w/child-03"),
    };
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let engine = ScanEngine::new(Arc::new(fs), ScanPolicy::default()).with_jobs(4);
        let result = engine.run(
            Path::new("/w"),
            ScanScope::Full,
            &CancelToken::new(),
            Timestamp::UNIX_EPOCH,
            None,
            &|_| {},
        );
        let message = match result {
            Ok(_) => "unexpected success".to_owned(),
            Err(error) => error.to_string(),
        };
        let _ = sender.send(message);
    });
    let message = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("a worker panic must not hang the scan");
    assert!(
        message.contains("panic") || message.contains("internal"),
        "unexpected result: {message}"
    );
}

#[test]
fn scan_crosses_mount_when_allowed() {
    let fs = MemFs::builder()
        .dir("/w")
        .mount("/w/mnt", crate::fs::DeviceId(2))
        .file("/w/mnt/f", 1000)
        .build();
    let policy = ScanPolicy {
        same_filesystem: false,
        ..ScanPolicy::default()
    };
    let outcome = run(fs, "/w", ScanScope::Full, policy);
    let mount = outcome.dirs.iter().find(|d| d.path == "mnt").expect("mnt");
    assert_eq!(mount.flags & crate::domain::dir_flags::MOUNT_SKIPPED, 0);
    assert_eq!(mount.own.direct_files, 1);
    assert_eq!(mount.own.logical_size, 1000);
}

#[test]
fn scan_follow_symlinks_defaults_to_off() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/target")
        .file("/w/target/leaf", 100)
        .symlink("/w/link", "target")
        .build();

    let default = run(fs.clone(), "/w", ScanScope::Full, ScanPolicy::default());
    assert!(!default.dirs.iter().any(|dir| dir.path == "link"));
    assert_eq!(default.dirs[0].own.symlinks, 1);

    let following = run(
        fs,
        "/w",
        ScanScope::Full,
        ScanPolicy {
            follow_symlinks: true,
            ..ScanPolicy::default()
        },
    );
    assert!(dir_at(&following, "link").own.direct_files == 1);
}

#[test]
fn scan_self_symlink_loop_is_skipped() {
    let fs = MemFs::builder()
        .dir("/w")
        .file("/w/keep", 1)
        .symlink("/w/loop", "/w")
        .build();
    let outcome = run(
        fs,
        "/w",
        ScanScope::Full,
        ScanPolicy {
            follow_symlinks: true,
            ..ScanPolicy::default()
        },
    );
    assert_eq!(outcome.status, ScanState::Complete);
    assert_eq!(outcome.dirs[0].own.symlinks, 1);
    assert!(!outcome.dirs.iter().any(|dir| dir.path == "loop"));
    assert_eq!(outcome.errors.total, 0);
}

#[test]
fn scan_parent_child_symlink_loop_is_skipped() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .file("/w/a/f", 1)
        .symlink("/w/a/back", "/w")
        .build();
    let outcome = run(
        fs,
        "/w",
        ScanScope::Full,
        ScanPolicy {
            follow_symlinks: true,
            ..ScanPolicy::default()
        },
    );
    assert_eq!(outcome.status, ScanState::Complete);
    assert_eq!(dir_at(&outcome, "a").own.symlinks, 1);
    assert!(!outcome.dirs.iter().any(|dir| dir.path == "a/back"));
    assert_eq!(outcome.errors.total, 0);
}

#[test]
fn scan_sibling_symlinks_to_same_directory_are_not_loops() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/shared")
        .dir("/w/shared/sub")
        .file("/w/shared/sub/f", 10)
        .symlink("/w/left", "/w/shared")
        .symlink("/w/right", "/w/shared")
        .build();
    let outcome = run(
        fs,
        "/w",
        ScanScope::Full,
        ScanPolicy {
            follow_symlinks: true,
            ..ScanPolicy::default()
        },
    );
    assert_eq!(outcome.status, ScanState::Complete);
    assert_eq!(dir_at(&outcome, "left/sub").own.logical_size, 10);
    assert_eq!(dir_at(&outcome, "right/sub").own.logical_size, 10);
    assert_eq!(outcome.errors.total, 0);
}

#[test]
fn scan_follow_symlink_to_file_counts_bytes_without_top_file() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/store")
        .file("/w/store/target.txt", 500)
        .symlink("/w/link", "store/target.txt")
        .build();
    let outcome = run(
        fs,
        "/w",
        ScanScope::Full,
        ScanPolicy {
            follow_symlinks: true,
            ..ScanPolicy::default()
        },
    );
    let root = &outcome.dirs[0];
    assert_eq!(root.own.symlinks, 1);
    assert_eq!(root.own.direct_files, 0);
    assert_eq!(root.own.logical_size, 500);
    assert_eq!(root.own.allocated_size, 4096);
    assert!(root.top_files.is_empty());
}

#[test]
fn scan_follow_symlink_to_directory_creates_descendants() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/real")
        .dir("/w/real/sub")
        .file("/w/real/sub/leaf", 42)
        .symlink("/w/link", "real")
        .build();
    let outcome = run(
        fs,
        "/w",
        ScanScope::Full,
        ScanPolicy {
            follow_symlinks: true,
            ..ScanPolicy::default()
        },
    );
    let link = dir_at(&outcome, "link");
    assert_eq!(link.own.direct_dirs, 1);
    assert_eq!(dir_at(&outcome, "link/sub").own.logical_size, 42);
    assert_eq!(outcome.dirs[0].own.symlinks, 1);
}

#[test]
fn scan_follow_symlink_cross_filesystem_is_skipped() {
    let fs = MemFs::builder()
        .dir("/w")
        .mount("/w/mnt", DeviceId(2))
        .file("/w/mnt/f", 1000)
        .symlink("/w/link", "/w/mnt")
        .build();
    let outcome = run(
        fs,
        "/w",
        ScanScope::Full,
        ScanPolicy {
            follow_symlinks: true,
            ..ScanPolicy::default()
        },
    );
    let link = dir_at(&outcome, "link");
    assert_ne!(link.flags & crate::domain::dir_flags::MOUNT_SKIPPED, 0);
    assert!(!outcome.dirs.iter().any(|dir| dir.path == "link/f"));
    assert_eq!(outcome.dirs[0].own.symlinks, 1);
    assert_eq!(outcome.dirs[0].own.logical_size, 0);
}

#[test]
fn scan_following_parallel_matches_serial() {
    let policy = ScanPolicy {
        follow_symlinks: true,
        ..ScanPolicy::default()
    };
    let serial = normalize(run_with_jobs(
        follow_symlink_tree(),
        "/w",
        ScanScope::Full,
        policy.clone(),
        1,
    ));
    for jobs in [2, 4, 8] {
        let parallel = normalize(run_with_jobs(
            follow_symlink_tree(),
            "/w",
            ScanScope::Full,
            policy.clone(),
            jobs,
        ));
        assert_eq!(parallel, serial, "jobs={jobs}");
    }
}

fn follow_symlink_tree() -> MemFs {
    MemFs::builder()
        .dir("/w")
        .dir("/w/shared")
        .file("/w/shared/f", 10)
        .symlink("/w/left", "/w/shared")
        .symlink("/w/right", "/w/shared")
        .symlink("/w/file_link", "/w/shared/f")
        .symlink("/w/self", "/w")
        .symlink("/w/dangling", "/w/missing")
        .build()
}

#[test]
fn scan_subtree_uses_relative_prefix() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .dir("/w/a/b")
        .file("/w/a/b/f", 42)
        .file("/w/outside", 99)
        .build();
    // The service layer passes the monitored root; the subtree prefix is provided by `scope.path`.
    let outcome = run(
        fs,
        "/w",
        ScanScope::Subtree {
            path: "a".to_owned(),
        },
        ScanPolicy::default(),
    );
    assert_eq!(outcome.dirs[0].path, "a");
    assert_eq!(outcome.dirs[0].depth, 1);
    assert_eq!(outcome.dirs[0].own.logical_size, 0);
    assert!(outcome.dirs.iter().any(|d| d.path == "a/b"));
    assert_eq!(
        outcome
            .dirs
            .iter()
            .find(|d| d.path == "a/b")
            .expect("node a/b")
            .own
            .logical_size,
        42
    );
    assert!(!outcome.dirs.iter().any(|d| d.path == "outside"));
    assert_eq!(outcome.dirs[0].totals.logical_size, 42);
}

#[test]
fn scan_remove_before_scan_marks_inaccessible() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/gone")
        .remove_before_scan("/w/gone")
        .build();
    let outcome = run(fs, "/w", ScanScope::Full, ScanPolicy::default());
    let gone = outcome
        .dirs
        .iter()
        .find(|d| d.path == "gone")
        .expect("gone");
    assert_ne!(gone.flags & crate::domain::dir_flags::INACCESSIBLE, 0);
    assert_eq!(outcome.status, ScanState::Incomplete);
}

#[test]
fn scan_progress_is_throttled_and_carries_estimate() {
    let fs = MemFs::builder()
        .dir("/w")
        .file("/w/a", 1)
        .file("/w/b", 2)
        .build();
    let engine = ScanEngine::new(Arc::new(fs), ScanPolicy::default());
    let snapshots: Mutex<Vec<ProgressSnapshot>> = Mutex::new(Vec::new());
    engine
        .run(
            Path::new("/w"),
            ScanScope::Full,
            &CancelToken::new(),
            Timestamp::UNIX_EPOCH,
            Some(10),
            &|snapshot| {
                snapshots
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push(snapshot)
            },
        )
        .expect("scan");
    let snapshots = snapshots
        .into_inner()
        .unwrap_or_else(|error| error.into_inner());
    assert!(!snapshots.is_empty());
    assert!(snapshots.iter().all(|s| s.estimate.is_some()));
    assert!(snapshots.iter().all(|s| s.estimate <= Some(0.99)));
}

#[test]
fn exclude_matching_is_case_sensitive_when_requested() {
    let patterns = vec!["*.TMP".to_owned()];
    let sensitive = build_exclude(&patterns, true).expect("valid");
    let insensitive = build_exclude(&patterns, false).expect("valid");
    assert!(sensitive.is_match("a.TMP"));
    assert!(!sensitive.is_match("a.tmp"));
    assert!(insensitive.is_match("a.tmp"));
}

#[test]
fn scan_cancel_mid_dir() {
    use std::thread;
    use std::time::{Duration, Instant};

    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .file("/w/a/f", 100)
        .hold(1) // First read_dir (root directory) blocks
        .build();
    let observer = fs.clone();
    let token = CancelToken::new();
    let worker_token = token.clone();

    let handle = thread::spawn(move || {
        let engine = ScanEngine::new(Arc::new(fs), ScanPolicy::default());
        engine.run(
            Path::new("/w"),
            ScanScope::Full,
            &worker_token,
            Timestamp::UNIX_EPOCH,
            None,
            &|_| {},
        )
    });

    // Use `held_count` to synchronize: confirm the worker has reached the blocking point.
    let deadline = Instant::now() + Duration::from_secs(2);
    while observer.held_count() == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    assert!(
        observer.held_count() > 0,
        "scan did not reach the hold point"
    );
    token.cancel();
    observer.release();
    let result = handle.join().expect("scan thread");
    assert!(matches!(result, Err(ScanFatalError::Cancelled)));
}

/// Phase timing probe, skipped by default. After setting `PROBE_TREE=<real-directory>`, run it with a release build:
/// `PROBE_TREE=<tree> cargo test -p dirscope-core --release --lib probe_phase_timing -- --nocapture --test-threads=1`
///
/// Split one scan into three phases: traversal, aggregation, and record assembly. Replay aggregation and record assembly separately for timing,
/// and derive traversal by subtraction. Commits are outside the engine; subtract this outer duration from the full `scan` in `scripts/bench/perf.sh`.
/// The first run is a warm-up and is excluded from conclusions.
#[test]
fn probe_phase_timing() {
    use std::time::Instant;

    let Ok(tree) = std::env::var("PROBE_TREE") else {
        return;
    };
    let runs: usize = std::env::var("PROBE_RUNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    let jobs: usize = std::env::var("PROBE_JOBS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1);
    let mut engine = ScanEngine::new(Arc::new(crate::fs::real::RealFs), ScanPolicy::default());
    if jobs > 1 {
        engine = engine.with_jobs(jobs);
    }
    println!("probe_phase_timing tree={tree} runs={runs} jobs={jobs}");
    for run in 0..=runs {
        let started = Instant::now();
        let outcome = engine
            .run(
                Path::new(&tree),
                ScanScope::Full,
                &CancelToken::new(),
                Timestamp::UNIX_EPOCH,
                None,
                &|_| {},
            )
            .expect("scan should finish");
        let total = started.elapsed();

        let mut replay: Vec<crate::domain::DirRecord> = outcome
            .dirs
            .iter()
            .map(|record| crate::domain::DirRecord {
                dir_id: record.dir_id,
                parent_id: record.parent_id,
                name: record.name.clone(),
                depth: record.depth,
                path: record.path.clone(),
                own: record.own,
                totals: crate::domain::DirTotals::from_own(record.own),
                flags: record.flags,
                scanned_at: Timestamp::UNIX_EPOCH,
                top_files: Vec::new(),
            })
            .collect();
        let aggregate_started = Instant::now();
        crate::accounting::aggregate::aggregate(&mut replay);
        let aggregate = aggregate_started.elapsed();

        let build_started = Instant::now();
        std::hint::black_box(&replay);
        let build = build_started.elapsed();

        // Memory composition (RV-39): resident memory of the process immediately after traversal, compared with the space used by records and strings in the result.
        let record_bytes =
            std::mem::size_of::<crate::domain::DirRecord>() * outcome.dirs.capacity();
        let string_bytes: usize = outcome
            .dirs
            .iter()
            .map(|record| record.name.capacity() + record.path.capacity())
            .sum();
        let rss_kib = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .unwrap_or_default();
        println!(
            "  memory after walk: rss={}KiB records={}KiB strings={}KiB (record size {} bytes)",
            rss_kib,
            record_bytes / 1024,
            string_bytes / 1024,
            std::mem::size_of::<crate::domain::DirRecord>()
        );
        let walk = total.saturating_sub(aggregate + build);
        println!(
            "run {run}: dirs={} entries={} total={total:?} walk≈{walk:?} aggregate={aggregate:?} build≈{build:?}",
            outcome.dirs.len(),
            outcome.dirs[0].totals.total_files + outcome.dirs[0].totals.total_dirs,
        );
    }
}

// ---- Parallel traversal (experimental, 5-1) ----

/// A tree with mixed shapes: directories of varying width, nesting, hidden files, excluded entries,
/// inaccessible directories, hardlinks, sparse files, and symlinks.
fn mixed_tree() -> MemFs {
    let mut builder = MemFs::builder().dir("/w");
    for group in 0..8u64 {
        for dir in 0..40u64 {
            let base = format!("/w/g{group}/d{dir}");
            builder = builder.dir(&base);
            for file in 0..(dir % 7) {
                builder = builder.file(&format!("{base}/f{file}"), 100 + dir);
            }
        }
        builder = builder
            .dir(&format!("/w/g{group}/deep/a/b/c"))
            .file(&format!("/w/g{group}/deep/a/b/c/leaf"), 7)
            .file(&format!("/w/g{group}/.hidden"), 5)
            .file(&format!("/w/g{group}/skip.tmp"), 9)
            .dir(&format!("/w/g{group}/secret"))
            .denied(&format!("/w/g{group}/secret"))
            .hardlink(
                &format!("/w/g{group}/link_a"),
                &format!("/w/g{group}/link_b"),
                500,
            )
            .sparse(&format!("/w/g{group}/hole"), 1 << 30, 4096)
            .symlink(&format!("/w/g{group}/sym"), "d0");
    }
    builder.build()
}

type NormalizedDir = (
    String,
    Option<String>,
    u32,
    crate::domain::DirOwn,
    crate::domain::DirTotals,
    u8,
    Vec<crate::domain::TopFile>,
);

/// Remove parts that vary with thread scheduling (node order and numbering) while keeping all statistics, to make the two traversal paths comparable.
#[derive(Debug, PartialEq, Eq)]
struct Normalized {
    dirs: Vec<NormalizedDir>,
    errors: Vec<(String, String, String)>,
    scalars: (crate::domain::ScanState, u64, u64, u64, bool),
}

fn normalize(outcome: crate::domain::ScanOutcome) -> Normalized {
    let mut records: Vec<NormalizedDir> = outcome
        .dirs
        .iter()
        .map(|record| {
            let parent = record
                .parent_id
                .map(|parent| outcome.dirs[parent as usize].path.clone());
            (
                record.path.clone(),
                parent,
                record.depth,
                record.own,
                record.totals,
                record.flags,
                record.top_files.clone(),
            )
        })
        .collect();
    records.sort_by(|a, b| a.0.cmp(&b.0));
    let mut errors: Vec<(String, String, String)> = outcome
        .errors
        .entries
        .iter()
        .map(|entry| {
            (
                entry.path.clone(),
                format!("{:?}", entry.kind),
                entry.message.clone(),
            )
        })
        .collect();
    errors.sort();
    Normalized {
        dirs: records,
        errors,
        scalars: (
            outcome.status,
            outcome.errors.total as u64,
            outcome.vanished,
            outcome.hardlink_skipped,
            outcome.allocated_is_estimate,
        ),
    }
}

#[test]
fn parallel_walk_matches_serial_walk() {
    let serial = normalize(run(
        mixed_tree(),
        "/w",
        ScanScope::Full,
        ScanPolicy::default(),
    ));
    assert_eq!(serial.dirs.len(), 369, "8 × (40 + 5 + 1) + root");

    // Run several rounds: thread scheduling differs each time, so the result must be the same every time.
    for jobs in [2, 3, 8] {
        for _ in 0..5 {
            let fs = Arc::new(mixed_tree());
            let engine = ScanEngine::new(fs, ScanPolicy::default()).with_jobs(jobs);
            let outcome = engine
                .run(
                    Path::new("/w"),
                    ScanScope::Full,
                    &CancelToken::new(),
                    Timestamp::UNIX_EPOCH,
                    None,
                    &|_| {},
                )
                .expect("scan should finish");
            assert_eq!(normalize(outcome), serial, "jobs={jobs}");
        }
    }
}

#[test]
fn parallel_walk_keeps_parents_before_children() {
    let fs = Arc::new(mixed_tree());
    let outcome = ScanEngine::new(fs, ScanPolicy::default())
        .with_jobs(8)
        .run(
            Path::new("/w"),
            ScanScope::Full,
            &CancelToken::new(),
            Timestamp::UNIX_EPOCH,
            None,
            &|_| {},
        )
        .expect("scan should finish");
    // Node 0 is the root; every node's parent index is smaller than its own, which aggregation and persistence rely on.
    assert_eq!(outcome.dirs[0].path, "");
    for (index, record) in outcome.dirs.iter().enumerate() {
        if let Some(parent) = record.parent_id {
            assert!(
                (parent as usize) < index,
                "{} (#{index}) comes before its parent",
                record.path
            );
        }
    }
    // A child's depth equals its parent's depth plus one.
    for record in &outcome.dirs {
        if let Some(parent) = record.parent_id {
            assert_eq!(record.depth, outcome.dirs[parent as usize].depth + 1);
        }
    }
}

#[test]
fn parallel_root_inaccessible_returns_fatal() {
    let fs = Arc::new(MemFs::builder().dir("/w").denied("/w").build());
    let result = ScanEngine::new(fs, ScanPolicy::default()).with_jobs(4).run(
        Path::new("/w"),
        ScanScope::Full,
        &CancelToken::new(),
        Timestamp::UNIX_EPOCH,
        None,
        &|_| {},
    );
    assert!(matches!(result, Err(ScanFatalError::RootInaccessible(_))));
}

#[test]
fn parallel_cancel_during_scan_returns_cancelled() {
    use std::thread;
    use std::time::{Duration, Instant};

    let mut builder = MemFs::builder().dir("/w");
    for dir in 0..64 {
        builder = builder.dir(&format!("/w/d{dir}"));
    }
    // The first `read_dir` (root directory) blocks; the other directories are handled by the other three threads.
    let fs = builder.hold(1).build();
    let observer = fs.clone();
    let token = CancelToken::new();
    let worker_token = token.clone();

    // Use a channel instead of join: if a worker gets stuck "waiting for other threads to return directories",
    // join would wait forever and the test would hang instead of failing. A result must arrive within 5 seconds here.
    let (sender, receiver) = std::sync::mpsc::channel();
    let handle = thread::spawn(move || {
        let engine = ScanEngine::new(Arc::new(fs), ScanPolicy::default()).with_jobs(4);
        let result = engine.run(
            Path::new("/w"),
            ScanScope::Full,
            &worker_token,
            Timestamp::UNIX_EPOCH,
            None,
            &|_| {},
        );
        let _ = sender.send(());
        result
    });

    let deadline = Instant::now() + Duration::from_secs(2);
    while observer.held_count() == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    assert!(
        observer.held_count() > 0,
        "scan did not reach the hold point"
    );
    token.cancel();
    observer.release();
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(5)),
        Ok(()),
        "a cancelled parallel scan must return, not wait forever for other threads"
    );
    let result = handle.join().expect("scan thread");
    assert!(matches!(result, Err(ScanFatalError::Cancelled)));
}

#[test]
fn parallel_walk_emits_progress_from_the_calling_thread() {
    let mut builder = MemFs::builder().dir("/w");
    for dir in 0..8 {
        builder = builder.dir(&format!("/w/d{dir}"));
        for file in 0..10 {
            builder = builder.file(&format!("/w/d{dir}/f{file}"), 1);
        }
    }
    let fs = Arc::new(SlowFs {
        inner: builder.build(),
        delay: Duration::from_millis(10),
    });
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);

    let outcome = ScanEngine::new(fs, ScanPolicy::default())
        .with_jobs(4)
        .run(
            Path::new("/w"),
            ScanScope::Full,
            &CancelToken::new(),
            Timestamp::UNIX_EPOCH,
            None,
            &move |snapshot| sink.lock().expect("events").push(snapshot),
        )
        .expect("scan should finish");
    assert_eq!(outcome.dirs.len(), 9);

    let events = events.lock().expect("events");
    assert!(
        !events.is_empty(),
        "the caller must see progress while threads are still working"
    );
    assert!(
        events
            .iter()
            .all(|event| event.current_path.starts_with("/w"))
    );
}

#[test]
fn parallel_subtree_refresh_matches_serial() {
    let scope = ScanScope::Subtree {
        path: "g3".to_owned(),
    };
    let serial = normalize(run(
        mixed_tree(),
        "/w",
        scope.clone(),
        ScanPolicy::default(),
    ));
    let fs = Arc::new(mixed_tree());
    let parallel = ScanEngine::new(fs, ScanPolicy::default())
        .with_jobs(6)
        .run(
            Path::new("/w"),
            scope,
            &CancelToken::new(),
            Timestamp::UNIX_EPOCH,
            None,
            &|_| {},
        )
        .expect("scan should finish");
    assert_eq!(normalize(parallel), serial);
}
