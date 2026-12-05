//! Metadata retrieval and error-code classification on Unix.
//!
//! Functions in this module are not exported outside the crate; platform differences are allowed only here.

use std::io;
use std::os::unix::fs::MetadataExt;

use crate::domain::EntryErrorKind;

use super::{DeviceId, EntryKind, EntryStat, InodeKey};

const EPERM: i32 = 1;
const ENOENT: i32 = 2;
const ENOMEM: i32 = 12;
const EACCES: i32 = 13;
const ENOTDIR: i32 = 20;
const ENFILE: i32 = 23;
const EMFILE: i32 = 24;

/// Converts `Metadata` to `EntryStat`. The caller must provide metadata obtained without following symbolic links.
pub(crate) fn entry_stat(name: String, meta: &std::fs::Metadata) -> EntryStat {
    let kind = if meta.is_file() {
        EntryKind::File
    } else if meta.is_dir() {
        EntryKind::Dir
    } else if meta.file_type().is_symlink() {
        EntryKind::Symlink
    } else {
        EntryKind::Other
    };
    EntryStat {
        name,
        kind,
        // `st_size` is non-negative on Unix, so the conversion cannot overflow.
        size: meta.size(),
        // On APFS, directories and symbolic links always have a block count of 0; 0 is a valid value, not "unavailable".
        blocks: Some(meta.blocks()),
        nlink: u32::try_from(meta.nlink()).ok(),
        inode: Some(InodeKey {
            dev: meta.dev(),
            ino: meta.ino(),
        }),
        dev: DeviceId(meta.dev()),
    }
}

/// Classifies an I/O error by its raw error code.
pub(crate) fn classify_io_error(error: &io::Error) -> EntryErrorKind {
    match error.raw_os_error() {
        Some(EACCES | EPERM) => EntryErrorKind::PermissionDenied,
        Some(EMFILE | ENFILE | ENOMEM) => EntryErrorKind::ResourceExhausted,
        None | Some(_) => EntryErrorKind::Io,
    }
}

/// An entry vanished during scanning: `ENOENT` or `ENOTDIR`.
pub(crate) fn is_vanished(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(ENOENT | ENOTDIR))
}
