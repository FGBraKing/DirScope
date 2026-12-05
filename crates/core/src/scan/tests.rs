//! 扫描引擎的组件测试。
// 固定装置失败时直接 panic 能定位到具体用例，这里允许 unwrap/expect。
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
use crate::fs::{DeviceId, EntryError, EntryStat, FsBackend, PathInfo};

fn run(fs: MemFs, root: &str, scope: ScanScope, policy: ScanPolicy) -> crate::domain::ScanOutcome {
    let engine = ScanEngine::new(Arc::new(fs), policy);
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

    // 默认策略与产品默认值一致：隐藏文件计入。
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
    let excluded: u64 = outcome.dirs.iter().map(|d| d.own.excluded).sum();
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
fn scan_subtree_uses_relative_prefix() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .dir("/w/a/b")
        .file("/w/a/b/f", 42)
        .file("/w/outside", 99)
        .build();
    // 服务层传入的是监控根；子树前缀由 `scope.path` 提供。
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
        .hold(1) // 第一次 read_dir（根目录）阻塞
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

    // 用 held_count 对齐：确认工作线程已进入阻塞点。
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

/// 阶段计时探针，默认跳过。设置 `PROBE_TREE=<真实目录>` 后用 release 构建运行：
/// `PROBE_TREE=<树> cargo test -p dirscope-core --release --lib probe_phase_timing -- --nocapture --test-threads=1`
///
/// 把一次扫描拆成遍历、聚合、组装记录三段。聚合与组装单独重放一遍来计时，
/// 遍历取差值。提交不在引擎里，用 `scripts/bench/perf.sh` 的整次 `scan` 减去这里的外层耗时。
/// 第一次运行是预热，不计入结论。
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

        let mut replay: Vec<super::node::DirNode> = outcome
            .dirs
            .iter()
            .map(|record| super::node::DirNode {
                parent: record.parent_id.map(|parent| parent as u32),
                name: record.name.clone(),
                path: record.path.clone(),
                depth: record.depth,
                own: record.own,
                totals: crate::domain::DirTotals::from_own(record.own),
                flags: record.flags,
            })
            .collect();
        let aggregate_started = Instant::now();
        crate::accounting::aggregate::aggregate(&mut replay);
        let aggregate = aggregate_started.elapsed();

        let build_started = Instant::now();
        let rebuilt: Vec<crate::domain::DirRecord> = replay
            .into_iter()
            .enumerate()
            .map(|(index, node)| crate::domain::DirRecord {
                dir_id: index as u64,
                parent_id: node.parent.map(|parent| parent as u64),
                name: node.name,
                depth: node.depth,
                path: node.path,
                own: node.own,
                totals: node.totals,
                flags: node.flags,
                scanned_at: Timestamp::UNIX_EPOCH,
            })
            .collect();
        let build = build_started.elapsed();
        std::hint::black_box(&rebuilt);

        // 内存构成（RV-39）：遍历刚结束时进程的常驻内存，与结果里记录、字符串各占多少对照。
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

// ---- 并行遍历（实验，5-1）----

/// 一棵混合形态的树：宽窄不一的目录、嵌套、隐藏文件、被排除的条目、
/// 无权访问的目录、硬链接、稀疏文件与符号链接。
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

/// 去掉随线程调度变化的部分（节点顺序、编号），保留全部统计，便于比较两条遍历路径。
#[derive(Debug, PartialEq, Eq)]
struct Normalized {
    dirs: Vec<(
        String,
        Option<String>,
        u32,
        crate::domain::DirOwn,
        crate::domain::DirTotals,
        u8,
    )>,
    errors: Vec<(String, String, String)>,
    scalars: (crate::domain::ScanState, u64, u64, u64, bool),
}

fn normalize(outcome: crate::domain::ScanOutcome) -> Normalized {
    let mut records: Vec<(String, Option<String>, u32, _, _, u8)> = outcome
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

    // 多跑几轮：线程调度每次不同，结果必须每次都一样。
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
    // 第 0 个节点是根；每个节点的父节点下标都小于自己，聚合与落库依赖这一点。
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
    // 子节点深度等于父节点深度加一。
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
    // 第一次 read_dir（根目录）阻塞，其余目录由另外三个线程处理。
    let fs = builder.hold(1).build();
    let observer = fs.clone();
    let token = CancelToken::new();
    let worker_token = token.clone();

    // 用通道而不是 join：工作线程如果卡在"等待其他线程交还目录"上，
    // join 会永远等下去，测试表现为挂起而不是失败。这里 5 秒内必须拿到结果。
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
