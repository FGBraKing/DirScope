//! Builds the text for the progress line.

use std::time::Duration;

use dirscope_core::domain::ProgressSnapshot;

use crate::strings;

/// Formats a progress snapshot as status-line text.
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

/// Formats the scan duration.
pub fn elapsed_line(duration: Duration) -> String {
    dirscope_core::service::format_duration(duration)
}
