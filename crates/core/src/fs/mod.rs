//! Filesystem abstraction layer: the only boundary between the scan engine and the operating system.
//!
//! Reads only directory entry metadata; it does not open files or modify any entries.
//! Platform differences are confined to [`unix`] and [`RealFs::same_device`].

#[cfg(any(test, feature = "test-util"))]
pub(crate) mod mem;
pub(crate) mod real;
#[cfg(test)]
mod tests;
pub(crate) mod unix;

use std::io;
use std::path::{Path, PathBuf};

use crate::domain::EntryErrorKind;

/// Device number, from `st_dev`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceId(pub u64);

/// Type of a directory entry, without following symbolic links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// Regular file.
    File,
    /// Directory.
    Dir,
    /// Symbolic link.
    Symlink,
    /// Other types, such as FIFO, socket, or device files.
    Other,
}

/// Device and inode numbers of a file, used for hard-link deduplication.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InodeKey {
    /// `st_dev`.
    pub dev: u64,
    /// `st_ino`.
    pub ino: u64,
}

/// Metadata of a directory entry, without following symbolic links.
#[derive(Clone, Debug)]
pub struct EntryStat {
    /// Entry name. Raw bytes are converted via lossy UTF-8; see OQ-04.
    pub name: String,
    /// Entry type.
    pub kind: EntryKind,
    /// `st_size`, the logical size.
    pub size: u64,
    /// `st_blocks`; `None` when the platform does not provide it.
    pub blocks: Option<u64>,
    /// `st_nlink`; `None` when the platform does not provide it.
    pub nlink: Option<u32>,
    /// `(st_dev, st_ino)`; `None` when the platform does not provide it.
    pub inode: Option<InodeKey>,
    /// Device containing the entry.
    pub dev: DeviceId,
}

/// Metadata of a symbolic-link target, after following the whole chain.
#[derive(Clone, Debug)]
pub struct FollowStat {
    /// Canonical path of the resolved target.
    pub target: PathBuf,
    /// Device containing the target.
    pub dev: DeviceId,
    /// `(st_dev, st_ino)` of the target, used for loop detection.
    pub inode: InodeKey,
    /// Whether the target is a directory.
    pub is_dir: bool,
    /// `st_size` of the target.
    pub size: u64,
    /// `st_blocks` of the target; `None` when the platform does not provide it.
    pub blocks: Option<u64>,
    /// `st_nlink` of the target; `None` when the platform does not provide it.
    pub nlink: Option<u32>,
}

/// Read error for a single entry.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct EntryError {
    /// Error category.
    pub kind: EntryErrorKind,
    /// Error description.
    pub message: String,
    /// Whether the entry disappeared before being read (`ENOENT` or `ENOTDIR`).
    pub vanished: bool,
}

impl EntryError {
    /// Constructs an entry error from an I/O error, classified by the raw error code.
    pub fn from_io(error: &io::Error) -> Self {
        Self {
            kind: unix::classify_io_error(error),
            message: error.to_string(),
            vanished: unix::is_vanished(error),
        }
    }

    /// Constructs an entry error with a specified category.
    pub fn new(kind: EntryErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            vanished: false,
        }
    }
}

/// Accessibility information for a path, used for validation before adding a watched directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathInfo {
    /// Whether the path exists.
    pub exists: bool,
    /// Whether it is a directory.
    pub is_dir: bool,
    /// Whether it is readable.
    pub readable: bool,
    /// Whether it is a symbolic link.
    pub is_symlink: bool,
}

/// Contract for a filesystem backend. The scan engine depends only on this trait.
pub trait FsBackend: Send + Sync {
    /// Validates a scan root: exists, is a directory, and is readable. Returns the root device number.
    fn stat_root(&self, path: &Path) -> Result<DeviceId, EntryError>;

    /// Queries the existence, type, and accessibility of a path. Does not follow symbolic links.
    fn stat_path(&self, path: &Path) -> Result<PathInfo, EntryError>;

    /// Resolves symbolic links and returns metadata of the final target. Dangling links and link loops return `EntryError`.
    fn stat_follow(&self, path: &Path) -> Result<FollowStat, EntryError>;

    /// Streams the direct children of a directory. If an entry's metadata cannot be read, yields `Err` without aborting the batch.
    fn read_dir(
        &self,
        dir: &Path,
    ) -> Result<Box<dyn Iterator<Item = Result<EntryStat, EntryError>> + Send>, EntryError>;

    /// Resolves symbolic links and `.` and `..`, returning a canonical path.
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;

    /// Whether two device numbers belong to the same filesystem.
    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool;
}
