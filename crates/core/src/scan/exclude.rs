//! Exclusion rule matching. Rules apply to paths relative to the monitored directory root.

use globset::GlobSet;

/// Whether a path matches an exclusion rule.
pub(crate) fn is_excluded(exclude: &GlobSet, relative_path: &str) -> bool {
    !exclude.is_empty() && exclude.is_match(relative_path)
}

/// Join a parent directory's relative path and an entry name into a new relative path.
pub(crate) fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}
