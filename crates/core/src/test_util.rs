//! 测试辅助的导出点，由 `test-util` feature 开启。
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

/// 展示层测试使用的固定时钟时刻（2027-01-15 前后）。
pub const TEST_NOW_NANOS: i128 = 1_800_000_000_000_000_000;

/// 用内存文件系统与固定时钟构造服务；数据库仍落在真实临时目录里。
///
/// `config_text` 传空串时使用默认配置。监控目录由测试通过 [`AppService::add_watch`]
/// 添加，路径必须是 `fs` 中存在的条目。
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
