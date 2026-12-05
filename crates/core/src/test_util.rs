//! Export point for test helpers, enabled by the `test-util` feature.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use crate::config::app_config::load_config;
use crate::domain::{Clock, Timestamp};
use crate::service::{AppPaths, AppService};
use crate::storage::Store;
use crate::storage::sqlite::SqliteStore;

pub use crate::fs::mem::{MemFs, MemFsBuilder};
pub use crate::service::FixedClock;

/// Fixed clock instant used by presentation-layer tests (around 2027-01-15).
pub const TEST_NOW_NANOS: i128 = 1_800_000_000_000_000_000;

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
