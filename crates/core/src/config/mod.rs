//! 配置层：应用配置与监控清单的读写、路径规范化与展示格式化。
//!
//! 这一层只处理配置文件与数据目录，不访问被监控的用户目录。

pub(crate) mod app_config;
pub(crate) mod digest;
pub(crate) mod format;
pub(crate) mod input_path;
pub(crate) mod paths;
#[cfg(test)]
mod tests;
pub(crate) mod watchlist_file;

use std::path::PathBuf;

/// 配置层的错误。
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// 找不到用户主目录。
    #[error("cannot determine user home directory")]
    HomeNotFound,
    /// 配置文件语法错误，带文件、行号与列号。
    #[error("config syntax error in {path}:{line}:{column}: {message}")]
    Syntax {
        /// 文件路径。
        path: PathBuf,
        /// 行号，从 1 开始。
        line: usize,
        /// 列号，从 1 开始。
        column: usize,
        /// 错误说明。
        message: String,
    },
    /// 类型或取值校验失败。
    #[error("invalid config value {key}: {message}")]
    InvalidValue {
        /// 完整的键路径。
        key: String,
        /// 错误说明。
        message: String,
    },
    /// 清单损坏。
    #[error("watchlist is invalid at entry {index}: {message}")]
    WatchlistInvalid {
        /// 从 1 开始的条目序号。
        index: usize,
        /// 错误说明。
        message: String,
    },
    /// 文件或目录 I/O 失败。
    #[error("config I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// TOML 解析失败。
    #[error("config parse error: {0}")]
    Toml(#[from] toml::de::Error),
}

/// 加载配置时产生的告警，不阻止启动。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigWarning {
    /// 完整的键路径。
    pub key: String,
    /// 告警说明。
    pub message: String,
}
