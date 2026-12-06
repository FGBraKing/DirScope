//! Export point for test helpers, enabled by the `test-util` feature.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use crate::config::app_config::load_config;
use crate::domain::{Clock, ScanScope, Timestamp};
use crate::scan::ScanEngine;
use crate::scan::policy::ScanPolicy;
use crate::service::{AppPaths, AppService};
use crate::storage::Store;
use crate::storage::sqlite::SqliteStore;

pub use crate::fs::mem::{MemFs, MemFsBuilder};
pub use crate::service::FixedClock;

/// Fixed clock instant used by presentation-layer tests (around 2027-01-15).
pub const TEST_NOW_NANOS: i128 = 1_800_000_000_000_000_000;

/// Size of one in-scan directory node, exposed so the heap benchmark can normalize its readings.
pub fn dir_node_size() -> usize {
    std::mem::size_of::<crate::scan::node::DirNode>()
}

/// Runs one scan entirely in memory: no database, no service layer, no progress side effects.
///
/// Used by the heap benchmark to isolate scan-phase allocations. The returned outcome owns the
/// `DirRecord` array, so callers should drop it before sampling the post-scan live heap.
pub fn scan_in_memory(fs: MemFs, top_files: usize) -> usize {
    let engine = ScanEngine::with_clock(
        std::sync::Arc::new(fs),
        ScanPolicy {
            top_files,
            ..ScanPolicy::default()
        },
        std::sync::Arc::new(FixedClock::new(Timestamp::UNIX_EPOCH)),
    );
    let outcome = engine
        .run(
            std::path::Path::new("/w"),
            ScanScope::Full,
            &crate::domain::CancelToken::new(),
            Timestamp::UNIX_EPOCH,
            None,
            &|_| {},
        )
        .expect("in-memory scan must succeed");
    outcome.dirs.len()
}

/// Build a service with an in-memory filesystem and a fixed clock; the database still lives in a real temporary directory.
///
/// When `config_text` is empty, the default configuration is used. Watched directories are added by tests via [`AppService::add_watch`],
/// and each path must be an entry that exists in `fs`.
pub fn service_with_memfs(dir: &Path, fs: MemFs, config_text: &str) -> AppService {
    let paths = AppPaths::new(
        dir.join("config.toml"),
        dir.join("watchlist.toml"),
        dir.to_path_buf(),
    );
    let (config, _warnings) = load_config(config_text, &paths.config_file).expect("test config");
    let store: Arc<dyn Store> =
        Arc::new(SqliteStore::open(&dir.join("dirscope.db")).expect("test store"));
    let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(
        Timestamp::from_nanoseconds(TEST_NOW_NANOS).expect("fixed timestamp"),
    ));
    AppService::with_dependencies(paths, config, Vec::new(), store, Arc::new(fs), clock)
}
