//! 日志初始化：只写数据目录里的文件，不污染标准输出与标准错误。

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

/// 日志文件路径。
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("dirscope.log")
}

/// 初始化日志。`--verbose` 开到 DEBUG，否则只记 INFO 及以上。
///
/// 文件打不开时静默放弃：日志不能让命令行不可用。订阅者只能安装一次，
/// 重复调用（测试或同一进程内多次入口）以第一次为准。
pub fn init(data_dir: &Path, verbose: bool) {
    let path = path(data_dir);
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let Ok(file) = OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    let level = if verbose {
        tracing::Level::DEBUG
    } else {
        tracing::Level::INFO
    };
    let _ = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_ansi(false)
        .with_writer(file)
        .try_init();
}
