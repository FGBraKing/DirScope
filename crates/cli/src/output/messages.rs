//! User-visible CLI messages shared by the non-interactive commands.
//!
//! Keeping the wording here makes text changes local and keeps `commands`
//! focused on control flow. Machine-readable JSON field values stay in
//! `commands` because they are part of the output schema, not UI copy.
//!
//! Rust format strings must be literals, so templated messages are exposed as
//! functions that return the finished text.

use dirscope_core::domain::DisplayStatus;

pub const ERROR_KIND: &str = "error";
pub const INTERRUPTED_KIND: &str = "interrupted";
pub const INTERRUPTED: &str = "interrupted by Ctrl-C, exit code 130";
pub const PROVIDE_PATHS_OR_ALL: &str = "provide either paths or --all";
pub const NO_MATCHING_WATCH: &str = "no matching watched directory";
pub const WATCH_NOT_FOUND: &str = "watch not found";
pub const NO_PREVIOUS_SNAPSHOT: &str = "no previous snapshot";
pub const PRIVACY_HINT: &str = "grant access in System Settings > Privacy & Security";
pub const CONFIG_CHANGED: &str = "config changed";
pub const CACHE_OK: &str = "cache ok";

pub fn added(id: &str, path: &str) -> String {
    format!("added  {id}  {path}")
}

pub fn failed(path: &str, reason: &str) -> String {
    format!("failed  {path}  {reason}")
}

pub fn removed(id: &str) -> String {
    format!("removed  {id}")
}

pub fn total(allocated: &str, logical: &str, files: u64, dirs: u64) -> String {
    format!("TOTAL  {allocated}  {logical}  files: {files}  dirs: {dirs}")
}

pub fn scan_progress(path: &std::path::Path, entries: u64) -> String {
    format!("\rScanning {}... {entries} entries", path.display())
}

pub fn scan_reason(text: &str) -> String {
    format!("  reason: {text}")
}

pub fn scan_result(path: &str, state: &str, allocated: u64, errors: u32, reason: &str) -> String {
    format!("{path}  {state}  {allocated}  errors: {errors}{reason}")
}

pub fn report_watch(label: &str, size: &str) -> String {
    format!("{label}  {size}")
}

pub fn report_dir(indent: &str, path: &str, size: &str) -> String {
    format!("{indent}{path}  {size}")
}

pub fn report_top_file(indent: &str, name: &str, allocated: &str, logical: &str) -> String {
    format!("{indent}{name}  allocated: {allocated}  logical: {logical}")
}

pub fn not_scanned(path: &std::path::Path) -> String {
    format!("{} (not scanned)", path.display())
}

pub fn watch_not_found(input: &str) -> String {
    format!("watch not found: {input}")
}

pub fn invalid_sort_key(sort: &str) -> String {
    format!("invalid sort key: {sort}")
}

pub fn state_label(status: DisplayStatus) -> String {
    match status {
        DisplayStatus::Queued => "queued".to_owned(),
        DisplayStatus::Running => "scanning".to_owned(),
        DisplayStatus::Missing => "missing".to_owned(),
        DisplayStatus::NeverScanned => "never".to_owned(),
        DisplayStatus::Stale => "stale".to_owned(),
        DisplayStatus::Incomplete => "incomplete".to_owned(),
        DisplayStatus::Complete => "ok".to_owned(),
    }
}
