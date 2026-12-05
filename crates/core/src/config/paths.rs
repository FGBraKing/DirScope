//! Locating the configuration directory and data directory.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::ConfigError;

/// Platform default configuration directory.
pub fn default_config_dir() -> Result<PathBuf, ConfigError> {
    let home = env::var_os("HOME").ok_or(ConfigError::HomeNotFound)?;
    let home = PathBuf::from(home);
    #[cfg(target_os = "macos")]
    {
        Ok(home
            .join("Library")
            .join("Application Support")
            .join("dirscope"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        match env::var_os("XDG_CONFIG_HOME") {
            Some(base) => Ok(PathBuf::from(base).join("dirscope")),
            None => Ok(home.join(".config").join("dirscope")),
        }
    }
}

/// Platform default data directory. On macOS it is the same as the configuration directory.
pub fn default_data_dir() -> Result<PathBuf, ConfigError> {
    #[cfg(target_os = "macos")]
    {
        default_config_dir()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let home = env::var_os("HOME").ok_or(ConfigError::HomeNotFound)?;
        match env::var_os("XDG_DATA_HOME") {
            Some(base) => Ok(PathBuf::from(base).join("dirscope")),
            None => Ok(PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("dirscope")),
        }
    }
}

/// Directory locations after resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPaths {
    /// Directory containing the configuration file.
    pub config_dir: PathBuf,
    /// Path to `config.toml`.
    pub config_file: PathBuf,
    /// Path to `watchlist.toml`.
    pub watchlist_file: PathBuf,
    /// Data directory.
    pub data_dir: PathBuf,
}

/// Resolve directory locations.
///
/// `config_file` takes priority, and its parent directory is also used as the configuration directory; `data_dir_cli` takes priority over the value in the configuration.
pub fn resolve_paths(
    config_file: Option<&Path>,
    data_dir_cli: Option<&Path>,
    configured_data_dir: Option<&Path>,
) -> Result<ResolvedPaths, ConfigError> {
    let (config_dir, config_path) = match config_file {
        Some(path) => (
            path.parent()
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf(),
            path.to_path_buf(),
        ),
        None => {
            let dir = default_config_dir()?;
            (dir.clone(), dir.join("config.toml"))
        }
    };
    // Relative data directories are resolved against the configuration file, so the same configuration points to the same data even when the working directory changes.
    let resolve_data_dir = |path: &std::path::Path| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            config_dir.join(path)
        }
    };
    let data_dir = match (data_dir_cli, configured_data_dir) {
        (Some(path), _) => resolve_data_dir(path),
        (None, Some(path)) => resolve_data_dir(path),
        (None, None) => default_data_dir()?,
    };
    Ok(ResolvedPaths {
        watchlist_file: config_dir.join("watchlist.toml"),
        config_dir,
        config_file: config_path,
        data_dir,
    })
}

/// Ensure the data directory exists and create `locks/` and `logs/`.
pub fn ensure_data_dir(data_dir: &Path) -> Result<(), ConfigError> {
    fs::create_dir_all(data_dir.join("locks"))?;
    fs::create_dir_all(data_dir.join("logs"))?;
    Ok(())
}
