//! 进度行的文本构造。

use std::time::Duration;

use dirscope_core::domain::ProgressSnapshot;

use crate::strings;

/// 把进度快照格式化为状态行文本。
pub fn progress_line(name: &str, progress: &ProgressSnapshot) -> String {
    let estimate = progress
        .estimate
        .map(|value| format!("  {}{:.0}%", strings::ESTIMATED, value * 100.0))
        .unwrap_or_default();
    format!(
        "{name}  {} {}  {} {}  {} {}{}  {} {}",
        strings::LABEL_ENTRIES,
        progress.entries,
        strings::LABEL_BYTES,
        progress.bytes,
        strings::LABEL_ERRORS,
        progress.errors,
        estimate,
        strings::LABEL_PATH,
        progress.current_path.display(),
    )
}

/// 格式化扫描耗时。
pub fn elapsed_line(duration: Duration) -> String {
    dirscope_core::service::format_duration(duration)
}
