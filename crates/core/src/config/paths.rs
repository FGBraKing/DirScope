//! 配置目录与数据目录的定位。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::ConfigError;

/// 平台默认的配置目录。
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

/// 平台默认的数据目录。macOS 上与配置目录相同。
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

/// resolve 后的目录位置。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPaths {
    /// 配置文件所在目录。
    pub config_dir: PathBuf,
    /// `config.toml` 的路径。
    pub config_file: PathBuf,
    /// `watchlist.toml` 的路径。
    pub watchlist_file: PathBuf,
    /// 数据目录。
    pub data_dir: PathBuf,
}

/// 解析目录位置。
///
/// `config_file` 优先，它所在目录同时作为配置目录；`data_dir_cli` 优先于配置里的值。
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
    // 相对的数据目录相对配置文件解析，同一份配置换工作目录仍指向同一处数据。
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

/// 确保数据目录存在，并创建 `locks/` 与 `logs/`。
pub fn ensure_data_dir(data_dir: &Path) -> Result<(), ConfigError> {
    fs::create_dir_all(data_dir.join("locks"))?;
    fs::create_dir_all(data_dir.join("logs"))?;
    Ok(())
}
