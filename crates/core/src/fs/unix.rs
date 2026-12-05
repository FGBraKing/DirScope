//! Unix 平台上的元数据取值与错误码分类。
//!
//! 模块内的函数不公开给 crate 外；平台差异只允许出现在这里。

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

/// 把 `Metadata` 转换为 `EntryStat`。调用方需要给出不跟随符号链接得到的元数据。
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
        // `st_size` 在 Unix 上非负，转换不会溢出。
        size: meta.size(),
        // APFS 上目录与符号链接的块数恒为 0，0 是有效值而不是"不可用"。
        blocks: Some(meta.blocks()),
        nlink: u32::try_from(meta.nlink()).ok(),
        inode: Some(InodeKey {
            dev: meta.dev(),
            ino: meta.ino(),
        }),
        dev: DeviceId(meta.dev()),
    }
}

/// 按原始错误码分类 I/O 错误。
pub(crate) fn classify_io_error(error: &io::Error) -> EntryErrorKind {
    match error.raw_os_error() {
        Some(EACCES | EPERM) => EntryErrorKind::PermissionDenied,
        Some(EMFILE | ENFILE | ENOMEM) => EntryErrorKind::ResourceExhausted,
        None | Some(_) => EntryErrorKind::Io,
    }
}

/// 条目在扫描中消失：`ENOENT` 或 `ENOTDIR`。
pub(crate) fn is_vanished(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(ENOENT | ENOTDIR))
}
