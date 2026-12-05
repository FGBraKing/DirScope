//! 应用服务层：展示层唯一的入口，编排配置、清单、存储、扫描与计量。
//!
//! 业务代码获取时间只通过 [`Clock`]；生产用 [`SystemClock`]，测试用固定时钟。

/// 配置里的陈旧阈值；由同一份展示偏好提供，避免两处解析。
pub(super) fn stale_threshold(config: &AppConfig) -> Duration {
    DisplayPreferences::from_config(config).stale_after
}

/// 快照是否陈旧。时间一律经注入的时钟取得。
pub(super) fn is_stale(now: Timestamp, finished_at: Timestamp, threshold: Duration) -> bool {
    let elapsed = now
        .as_nanoseconds()
        .saturating_sub(finished_at.as_nanoseconds());
    let limit = i128::try_from(threshold.as_nanos()).unwrap_or(i128::MAX);
    elapsed > limit
}

/// 只有数据库损坏才允许 `--recover-cache` 改名重建；版本过新、I/O 失败等不能丢数据。
pub fn is_corrupt_storage_error(error: &ServiceError) -> bool {
    matches!(error, ServiceError::Storage(StorageError::Corrupt(_)))
}

pub mod coordinator;
pub mod views;

mod app;
mod inner;
mod preferences;
mod queries;
#[cfg(test)]
mod tests;

pub use app::AppService;
pub use coordinator::ScanEvent;
pub use preferences::{ColorMode, DisplayPreferences};
// 展示层共用的口径与格式化函数，由内部模块重新导出。
pub use crate::accounting::overview::{Delta, DeltaUnavailable, SizeBasis};
pub use crate::config::format::{
    Units, format_absolute_time, format_duration, format_relative_time, format_size,
};
pub use crate::config::input_path::normalize as normalize_for_cli;
// 数据库损坏时的恢复入口，不经过应用服务。
pub use crate::storage::sqlite::recover_corrupt_database;
pub use views::{
    ChildRow, CommitSummary, DirViewModel, ErrorPage, OverviewModel, Report, SortKey, WatchDetails,
    WatchReport, WatchView,
};

use std::path::PathBuf;
use std::time::Duration;

use crate::config::app_config::{AppConfig, load_config_file};

use crate::config::ConfigError;
use crate::config::paths::{default_config_dir, resolve_paths};
use crate::domain::{ScanFatalError, Timestamp, WatchId};
use crate::storage::StorageError;

/// 当前时间的来源。业务代码不直接读取系统时钟。
pub trait Clock: Send + Sync {
    /// 返回调用时刻的 UTC 时间点。
    fn now(&self) -> Timestamp;
}

/// 生产环境使用的系统时钟。
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let nanos = jiff::Timestamp::now().as_nanosecond();
        match Timestamp::from_nanoseconds(nanos) {
            Ok(ts) => ts,
            Err(_) => Timestamp::UNIX_EPOCH,
        }
    }
}

/// 测试使用的固定时钟，只在 `test-util` feature 下导出。
#[cfg(any(test, feature = "test-util"))]
#[derive(Clone, Debug)]
pub struct FixedClock {
    now: Timestamp,
}

#[cfg(any(test, feature = "test-util"))]
impl FixedClock {
    /// 构造一个始终返回同一时间点的时钟。
    pub fn new(now: Timestamp) -> Self {
        Self { now }
    }
}

#[cfg(any(test, feature = "test-util"))]
impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.now
    }
}

/// 命令行传入的覆盖项。
#[derive(Clone, Debug, Default)]
pub struct RunOverrides {
    /// 命令行指定的配置文件。
    pub config: Option<PathBuf>,
    /// 命令行指定的数据目录。
    pub data_dir: Option<PathBuf>,
    /// 命令行指定的工作线程数。
    pub jobs: Option<usize>,
}

/// 显式指定的文件路径，供测试与命令行使用。
#[derive(Clone, Debug)]
pub struct AppPaths {
    /// 配置文件路径。
    pub config_file: PathBuf,
    /// 清单文件路径。
    pub watchlist_file: PathBuf,
    /// 数据目录。
    pub data_dir: PathBuf,
}

impl AppPaths {
    /// 先定位配置文件并读取其中的 `storage.data_dir`，再解析全部路径。
    /// 命令行 `--data-dir` 优先于配置文件。
    pub fn resolve(overrides: &RunOverrides) -> Result<Self, ServiceError> {
        let config_file = match overrides.config.as_deref() {
            Some(path) => path.to_path_buf(),
            None => default_config_dir()?.join("config.toml"),
        };
        let (config, _warnings) = load_config_file(&config_file)?;
        let resolved = resolve_paths(
            Some(&config_file),
            overrides.data_dir.as_deref(),
            config.storage.data_dir.as_deref(),
        )?;
        Ok(Self {
            config_file: resolved.config_file,
            watchlist_file: resolved.watchlist_file,
            data_dir: resolved.data_dir,
        })
    }

    /// 使用显式路径，供测试构造。
    pub fn new(config_file: PathBuf, watchlist_file: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            config_file,
            watchlist_file,
            data_dir,
        }
    }
}

/// 清单操作错误。
#[derive(Debug, thiserror::Error)]
pub enum WatchlistError {
    /// 路径不存在。
    #[error("path does not exist: {0}")]
    NotFound(String),
    /// 路径不是目录。
    #[error("path is not a directory: {0}")]
    NotDirectory(String),
    /// 路径不可读。
    #[error("path is not readable: {0}")]
    Unreadable(String),
    /// 与现有监控目录重复。
    #[error("path is already watched: {0}")]
    Duplicate(String),
    /// 找不到监控条目。
    #[error("watch not found: {0}")]
    NotFoundWatch(String),
}

/// 应用服务错误。
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// 配置错误。
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// 清单错误。
    #[error(transparent)]
    Watchlist(#[from] WatchlistError),
    /// 扫描致命错误。
    #[error(transparent)]
    Scan(#[from] ScanFatalError),
    /// 存储错误。
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// 已在扫描中。
    #[error("{0} is already being scanned")]
    AlreadyScanning(WatchId),
    /// 扫描被取消。
    #[error("scan cancelled")]
    Cancelled,
    /// 参数非法。
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    /// 一般说明。
    #[error("{0}")]
    Message(String),
}
