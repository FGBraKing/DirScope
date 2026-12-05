//! Configuration layer: reading and writing application configuration and the watchlist, path normalization, and display formatting.
//!
//! This layer only handles configuration files and the data directory; it does not access watched user directories.

pub(crate) mod app_config;
pub(crate) mod digest;
pub(crate) mod format;
pub(crate) mod input_path;
pub(crate) mod paths;
#[cfg(test)]
mod tests;
pub(crate) mod watchlist_file;

use std::path::PathBuf;

/// Errors from the configuration layer.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Could not find the user's home directory.
    #[error("cannot determine user home directory")]
    HomeNotFound,
    /// Configuration file syntax error, with file, line number, and column number.
    #[error("config syntax error in {path}:{line}:{column}: {message}")]
    Syntax {
        /// File path.
        path: PathBuf,
        /// Line number, starting from 1.
        line: usize,
        /// Column number, starting from 1.
        column: usize,
        /// Error description.
        message: String,
    },
    /// Type or value validation failed.
    #[error("invalid config value {key}: {message}")]
    InvalidValue {
        /// Full key path.
        key: String,
        /// Error description.
        message: String,
    },
    /// Watchlist is corrupted.
    #[error("watchlist is invalid at entry {index}: {message}")]
    WatchlistInvalid {
        /// 1-based entry index.
        index: usize,
        /// Error description.
        message: String,
    },
    /// File or directory I/O failed.
    #[error("config I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// TOML parsing failed.
    #[error("config parse error: {0}")]
    Toml(#[from] toml::de::Error),
}

/// Warning produced while loading configuration; does not prevent startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigWarning {
    /// Full key path.
    pub key: String,
    /// Warning description.
    pub message: String,
}
