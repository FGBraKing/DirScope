//! 领域模型：共享类型与错误，不依赖 core 的其他模块，也不做 I/O。

pub mod error;
pub mod scan;
pub mod snapshot;
pub mod status;
pub mod time;
pub mod watch;

pub use error::{
    EntryErrorKind, ErrorEntry, ErrorList, ErrorListBuilder, MAX_STORED_ERRORS, ScanFatalError,
};
pub use scan::{ProgressSnapshot, ScanOutcome, ScanScope, ScanState};
pub use snapshot::{DirOwn, DirRecord, DirTotals, SnapshotMeta, dir_flags};
pub use status::{AttemptRecord, DisplayStatus, WatchStatus};
pub use time::{Timestamp, TimestampError};
pub use watch::{Watch, WatchId, WatchOverrides};
