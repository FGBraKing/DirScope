//! All UI copy is centralized here and is in English.

/// Application title.
pub const TITLE: &str = "DirScope";
/// Help hint.
pub const HELP_HINT: &str = "? help  q quit  c cancel";
/// Explorer help hint.
pub const EXPLORER_HELP_HINT: &str = "? help  q overview  b crumb  c cancel";
/// Message for a terminal that is too small.
pub const TOO_SMALL: &str = "Terminal too small";
/// Estimated-value marker.
pub const ESTIMATED: &str = "≈";
/// Warning marker.
pub const WARNING: &str = "!";
/// Overlap marker.
pub const OVERLAP: &str = "overlap";

/// Title for the add-directory overlay.
pub const ADD_TITLE: &str = "Add watch directory";
/// Title for the removal confirmation overlay.
pub const REMOVE_TITLE: &str = "Remove watch";
/// Title for the quit confirmation overlay.
pub const QUIT_TITLE: &str = "Quit DirScope";
/// Help title.
pub const HELP_TITLE: &str = "Help";
/// Details title.
pub const DETAILS_TITLE: &str = "Watch details";
/// Sort-menu title.
pub const SORT_TITLE: &str = "Sort by";
/// Error-list title.
pub const ERRORS_TITLE: &str = "Scan errors";
/// Blocking-error title.
pub const FATAL_TITLE: &str = "Cannot start DirScope";
/// Suggested action for a blocking error.
pub const FATAL_ADVICE: &str =
    "Check the configuration and the data directory. If the cache is corrupt, reset it.";
/// Key hint when recovery is available.
pub const FATAL_HINT: &str = "r reset cache   q quit";
/// Key hint when recovery is unavailable.
pub const FATAL_QUIT_HINT: &str = "q quit";

/// Message for an empty watchlist.
pub const EMPTY_WATCHES: &str = "No watched directories. Press 'a' to add one.";
/// Message for no subdirectories.
pub const EMPTY_CHILDREN: &str = "No subdirectories in this snapshot.";
/// Message for an empty error list.
pub const NO_ERRORS: &str = "No scan errors recorded.";
/// Message when no snapshot exists.
pub const NO_SNAPSHOT: &str = "never scanned";
/// Scanning status text.
pub const SCANNING: &str = "scanning";
/// Queued status text.
pub const QUEUED: &str = "queued";
/// Scan-complete status text.
pub const COMPLETE: &str = "complete";
/// Message for an inaccessible path.
pub const MISSING: &str = "path unavailable";
/// Marker explaining that the number on a missing-directory row is a historical value.
pub const LAST_SNAPSHOT: &str = "last snapshot";
/// Hint that the total includes partial-refresh data.
pub const PARTIAL_HINT: &str = "includes partial refresh";
/// Empty-directory message.
pub const EMPTY_DIR: &str = "empty";
/// Message for a directory with no access.
pub const NO_ACCESS: &str = "no access";
/// Stale status text.
pub const STALE: &str = "stale";
/// Incomplete status text.
pub const INCOMPLETE: &str = "incomplete";

/// Prefix for scan-failure messages.
pub const SCAN_FAILED: &str = "scan failed";
/// Notice when the deferred database integrity check finds corruption.
pub const INTEGRITY_FAILED: &str = "cache check failed";
/// Recovery advice shown with the integrity failure notice.
pub const RECOVER_HINT: &str = "restart with --recover-cache";
/// Prefix for a terminal input failure that forces the UI to exit.
pub const INPUT_FAILED: &str = "input failed";
/// Build the full fatal-screen body: reason, advice, and the key hint for the recovery mode.
pub fn fatal_body(message: &str, recoverable: bool) -> String {
    let hint = if recoverable {
        FATAL_HINT
    } else {
        FATAL_QUIT_HINT
    };
    format!("{message}\n\n{FATAL_ADVICE}\n\n{hint}")
}

/// Prefix for a failed request to start a scan.
pub const SCAN_REQUEST_FAILED: &str = "cannot start scan";
/// Notice when the details view cannot be loaded.
pub const DETAILS_UNAVAILABLE: &str = "details unavailable";
/// Scan-cancellation message.
pub const SCAN_CANCEL_REQUESTED: &str = "cancel requested";
/// Message when there is no scan to cancel.
pub const NO_ACTIVE_SCAN: &str = "no active scan to cancel";
/// Message when scan progress is unknown.
pub const SCAN_PROGRESS_NONE: &str = "no active scan";
/// Prefix for add-failure messages.
pub const ADD_FAILED: &str = "could not add watch";
/// Message for a path that does not exist.
pub const PATH_NOT_FOUND: &str = "path does not exist";
/// Message for a path that is not a directory.
pub const PATH_NOT_DIRECTORY: &str = "path is not a directory";
/// Message for an unreadable path.
pub const PATH_NOT_READABLE: &str = "path is not readable";
/// Message for a path that is already watched.
pub const PATH_ALREADY_WATCHED: &str = "path is already watched";
/// Message for a path that overlaps an existing watch.
pub const PATH_OVERLAPS: &str = "overlaps an existing watch";
/// Validation-success message.
pub const READY_TO_ADD: &str = "ready to add";
/// Message for a path absent from the snapshot.
pub const PATH_NOT_IN_SNAPSHOT: &str = "path not in snapshot";

/// Delta value when there is no previous snapshot.
pub const DELTA_NEW: &str = "new";
/// Delta value when the configuration changes.
pub const DELTA_UNAVAILABLE: &str = "-";
/// Block characters used by the details trend sparkline, from lowest to highest.
pub const SPARKLINE_BLOCKS: &str = "▁▂▃▄▅▆▇█";

/// Sort-menu help text.
pub const SORT_HINT: &str = "↑↓ select  Enter confirm  Esc cancel";
/// Marker for the active sort option.
pub const CURRENT_MARK: &str = "(current)";
/// Paging hint for the error list.
pub const ERRORS_HINT: &str = "PgUp/PgDn pages  Esc close";
/// Overlay-close hint.
pub const CLOSE_HINT: &str = "Esc close";
/// Help body text.
pub const HELP_BODY: &str = "? help  q quit  c cancel scan  b crumb  a add  d remove  s sort  i details  e errors  r refresh subtree  R refresh all  Home/End first/last  PgUp/PgDn pages";
/// Removal-confirmation body text.
pub const REMOVE_BODY: &str = "Remove this watch and its scan data? [y/N]";
/// Quit-confirmation body text.
pub const QUIT_BODY: &str = "A scan is running. Quit and discard it? [y/N]";
/// Error kind: permission denied.
pub const ERROR_PERMISSION: &str = "permission denied";
/// Error kind: general I/O.
pub const ERROR_IO: &str = "I/O error";
/// Error kind: resource exhausted.
pub const ERROR_RESOURCE: &str = "resource exhausted";
/// Error kind: other.
pub const ERROR_OTHER: &str = "other";
/// Hint for known macOS protected paths.
pub const PRIVACY_HINT: &str = "grant access in System Settings > Privacy & Security";

/// Ellipsis used for truncated text.
pub const ELLIPSIS: &str = "…";
/// Label: number of watches.
pub const LABEL_WATCHES: &str = "watches:";
/// Label: total.
pub const LABEL_TOTAL: &str = "total:";
/// Label: file count.
pub const LABEL_FILES: &str = "files:";
/// Label: directory count.
pub const LABEL_DIRS: &str = "dirs:";
/// Label: error count.
pub const LABEL_ERRORS: &str = "errors:";
/// Short label: error count.
pub const LABEL_ERRORS_SHORT: &str = "err:";
/// Label: overlap count.
pub const LABEL_OVERLAPS: &str = "overlaps:";
/// Label: logical size.
pub const LABEL_LOGICAL: &str = "logical:";
/// Label: own usage.
pub const LABEL_OWN: &str = "own:";
/// Label: scan time.
pub const LABEL_SCAN: &str = "scan:";
/// Label: scan ID.
pub const LABEL_SCAN_ID: &str = "scan";
/// Label: progress entry count.
pub const LABEL_ENTRIES: &str = "entries:";
/// Label: progress byte count.
pub const LABEL_BYTES: &str = "bytes:";
/// Label: current path.
pub const LABEL_PATH: &str = "path:";
/// Label: page number.
pub const LABEL_PAGE: &str = "page:";
/// Label: error-kind counts.
pub const LABEL_KINDS: &str = "kinds:";
/// Label: status.
pub const LABEL_STATUS: &str = "status:";
/// Label: last attempt.
pub const LABEL_LAST_ATTEMPT: &str = "last attempt:";
/// Current snapshot in the details view.
pub const LABEL_CURRENT: &str = "current";
/// Previous snapshot in the details view.
pub const LABEL_PREVIOUS: &str = "previous";
/// Label: scan finish time.
pub const LABEL_FINISHED: &str = "finished:";
/// Label: canonical path of a watched directory.
pub const LABEL_CANONICAL: &str = "canonical:";
/// Label: scan start time.
pub const LABEL_STARTED: &str = "started:";
/// Label: scan duration.
pub const LABEL_DURATION: &str = "duration:";
/// Label: configuration digest of a snapshot.
pub const LABEL_CONFIG: &str = "config:";
/// Label: per-watch scan overrides.
pub const LABEL_OVERRIDES: &str = "overrides:";
/// Text when a watch has no overrides.
pub const OVERRIDES_DEFAULT: &str = "default";
/// Label: retained-snapshot trend in the details view.
pub const LABEL_TREND: &str = "trend:";
/// Label: size change from the oldest to the newest retained snapshot.
pub const LABEL_CHANGE: &str = "change:";
/// Label: largest files in the current directory.
pub const LABEL_TOP_FILES: &str = "top files:";
/// Watch-root label used when details are opened from the overview.
pub const TOP_FILES_ROOT: &str = "watch root";
/// Empty Top-N list.
pub const NO_TOP_FILES: &str = "no top files";
/// Short allocated-size label in the Top-N list.
pub const LABEL_ALLOCATED_SHORT: &str = "allocated:";
