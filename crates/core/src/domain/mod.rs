//! Domain model: shared types and errors, with no dependencies on other core modules and no I/O.

pub mod cancel;
pub mod error;
pub mod scan;
pub mod snapshot;
pub mod status;
pub mod time;
pub mod watch;

pub use cancel::CancelToken;
pub use error::{
    EntryErrorKind, ErrorEntry, ErrorList, ErrorListBuilder, MAX_STORED_ERRORS, ScanFatalError,
};
pub use scan::{ProgressSnapshot, ScanOutcome, ScanScope, ScanState};
pub use snapshot::{DirOwn, DirRecord, DirTotals, SnapshotMeta, TopFile, dir_flags};
pub use status::{AttemptRecord, DisplayStatus, WatchStatus};
#[cfg(any(test, feature = "test-util"))]
pub use time::FixedClock;
pub use time::{Clock, SystemClock, Timestamp, TimestampError};
pub use watch::{Watch, WatchId, WatchOverrides};
