//! Logging setup: writes only to a file in the data directory, without polluting stdout or stderr.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

/// Log file path.
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("dirscope.log")
}

/// Initializes logging. `--verbose` enables DEBUG; otherwise only INFO and above are recorded.
///
/// Gives up silently if the file cannot be opened: logging must not make the CLI unusable. The subscriber can be installed only once;
/// repeated calls (from tests or multiple entry points in one process) keep the first installation.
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
