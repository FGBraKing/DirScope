//! 进度行的文本构造。

use std::time::Duration;

use dirscope_core::domain::ProgressSnapshot;

/// 把进度快照格式化为状态行文本。
pub fn progress_line(name: &str, progress: &ProgressSnapshot) -> String {
    let elapsed = progress.started_at.as_nanoseconds();
    let _ = elapsed;
    let estimate = progress
        .estimate
        .map(|value| format!("  ~{:.0}%", value * 100.0))
        .unwrap_or_default();
    format!(
        "{name}  entries: {}  bytes: {}  errors: {}{estimate}  path: {}",
        progress.entries,
        progress.bytes,
        progress.errors,
        progress.current_path.display(),
    )
}

/// 格式化扫描耗时。
pub fn elapsed_line(duration: Duration) -> String {
    dirscope_core::service::format_duration(duration)
}
