//! Application service layer: the sole entry point for the UI, orchestrating configuration, the watchlist, storage, scanning, and accounting.
//!
//! Business code obtains time only through [`Clock`]; production uses [`SystemClock`] and tests use a fixed clock.

/// Stale threshold from the configuration; supplied by the same display preferences to avoid parsing it in two places.
pub(super) fn stale_threshold(config: &AppConfig) -> Duration {
    DisplayPreferences::from_config(config).stale_after
}

/// Whether a snapshot is stale. Time always comes from the injected clock.
pub(super) fn is_stale(now: Timestamp, finished_at: Timestamp, threshold: Duration) -> bool {
    let elapsed = now
        .as_nanoseconds()
        .saturating_sub(finished_at.as_nanoseconds());
    let limit = i128::try_from(threshold.as_nanos()).unwrap_or(i128::MAX);
    elapsed > limit
}

/// Only database corruption permits `--recover-cache` to rename and rebuild; newer schema versions, I/O failures, and similar cases must not discard data.
pub fn is_corrupt_storage_error(error: &ServiceError) -> bool {
    matches!(error, ServiceError::Storage(StorageError::Corrupt(_)))
}

/// Whether a permission error at `absolute_path` matches a known macOS protected location.
pub fn is_known_privacy_protected_path(kind: EntryErrorKind, absolute_path: &Path) -> bool {
    if kind != EntryErrorKind::PermissionDenied || !cfg!(target_os = "macos") {
        return false;
    }
    let Some(home) = env::var_os("HOME") else {
        return false;
    };
    let home = Path::new(&home);
    ["Desktop", "Documents", "Downloads", "Library/Mail"]
        .iter()
        .any(|relative| absolute_path.starts_with(home.join(relative)))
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
// Shared display conventions and formatting functions, re-exported from an internal module.
pub use crate::accounting::overview::{Delta, DeltaUnavailable, SizeBasis, delta};
pub use crate::config::format::{
    Units, format_absolute_time, format_duration, format_relative_time, format_size,
};
pub use crate::config::input_path::normalize as normalize_for_cli;
// Recovery entry point for a corrupt database; bypasses the application service.
pub use crate::storage::sqlite::recover_corrupt_database;
pub use views::{
    ChildRow, CommitSummary, DirViewModel, ErrorPage, OverviewModel, Report, SortKey, WatchDetails,
    WatchReport, WatchView,
};

use std::env;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::config::app_config::{AppConfig, load_config_file};

use crate::config::ConfigError;
use crate::config::paths::{default_config_dir, resolve_paths};
use crate::domain::{EntryErrorKind, ScanFatalError, Timestamp, WatchId};
use crate::storage::StorageError;

// The clock is defined in the lower-level domain to avoid scan and storage depending back on service; the original public path is preserved here.
pub use crate::domain::Clock;
#[cfg(any(test, feature = "test-util"))]
pub use crate::domain::FixedClock;
pub use crate::domain::SystemClock;
pub use crate::domain::TopFile;
pub use crate::scan::policy::{DEFAULT_TOP_FILES, MAX_JOBS, MAX_TOP_FILES};

/// Overrides passed on the command line.
#[derive(Clone, Debug, Default)]
pub struct RunOverrides {
    /// Configuration file specified on the command line.
    pub config: Option<PathBuf>,
    /// Data directory specified on the command line.
    pub data_dir: Option<PathBuf>,
    /// Number of worker threads specified on the command line.
    pub jobs: Option<usize>,
}

/// Explicit file paths, for tests and command-line use.
#[derive(Clone, Debug)]
pub struct AppPaths {
    /// Configuration file path.
    pub config_file: PathBuf,
    /// Watchlist file path.
    pub watchlist_file: PathBuf,
    /// Data directory.
    pub data_dir: PathBuf,
}

/// Convert a possibly relative data directory to an absolute path, because the configuration file is placed inside it.
fn absolute(path: &Path) -> Result<PathBuf, ConfigError> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    Ok(env::current_dir()?.join(path))
}

impl AppPaths {
    /// First locate the configuration file and read `storage.data_dir` from it, then resolve all paths.
    /// The command-line `--data-dir` takes precedence over the configuration file.
    ///
    /// When only `--data-dir` is provided without `--config`, the configuration directory also uses the data directory:
    /// the watchlist follows the configuration directory; otherwise `--data-dir` isolates only the database,
    /// and `add` would still write to the watchlist in the platform default directory (NFR-D-02).
    pub fn resolve(overrides: &RunOverrides) -> Result<Self, ServiceError> {
        let config_file = match (overrides.config.as_deref(), overrides.data_dir.as_deref()) {
            (Some(path), _) => path.to_path_buf(),
            (None, Some(data_dir)) => absolute(data_dir)?.join("config.toml"),
            (None, None) => default_config_dir()?.join("config.toml"),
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

    /// Use explicit paths, for test construction.
    pub fn new(config_file: PathBuf, watchlist_file: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            config_file,
            watchlist_file,
            data_dir,
        }
    }
}

/// Watchlist operation errors.
#[derive(Debug, thiserror::Error)]
pub enum WatchlistError {
    /// Path does not exist.
    #[error("path does not exist: {0}")]
    NotFound(String),
    /// Path is not a directory.
    #[error("path is not a directory: {0}")]
    NotDirectory(String),
    /// Path is not readable.
    #[error("path is not readable: {0}")]
    Unreadable(String),
    /// Duplicate of an existing watched directory.
    #[error("path is already watched: {0}")]
    Duplicate(String),
    /// Watched entry not found.
    #[error("watch not found: {0}")]
    NotFoundWatch(String),
}

/// Application service errors.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// Configuration error.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// Watchlist error.
    #[error(transparent)]
    Watchlist(#[from] WatchlistError),
    /// Fatal scan error.
    #[error(transparent)]
    Scan(#[from] ScanFatalError),
    /// Storage error.
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// Scan already in progress.
    #[error("{0} is already being scanned")]
    AlreadyScanning(WatchId),
    /// Scan cancelled.
    #[error("scan cancelled")]
    Cancelled,
    /// Invalid argument.
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    /// General message.
    #[error("{0}")]
    Message(String),
}
