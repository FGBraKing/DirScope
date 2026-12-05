//! 文件系统抽象层：扫描引擎与操作系统之间的唯一边界。
//!
//! 只读取目录项的元数据，不打开文件、不修改任何条目。
//! 平台差异集中在 [`unix`] 与 [`RealFs::same_device`] 两处。

#[cfg(any(test, feature = "test-util"))]
pub(crate) mod mem;
pub(crate) mod real;
#[cfg(test)]
mod tests;
pub(crate) mod unix;

use std::io;
use std::path::{Path, PathBuf};

use crate::domain::EntryErrorKind;

/// 设备号，来自 `st_dev`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceId(pub u64);

/// 目录项的类型，不跟随符号链接。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// 常规文件。
    File,
    /// 目录。
    Dir,
    /// 符号链接。
    Symlink,
    /// 其他类型，例如 FIFO、socket、设备文件。
    Other,
}

/// 文件的设备号与 inode 号，用于硬链接去重。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InodeKey {
    /// `st_dev`。
    pub dev: u64,
    /// `st_ino`。
    pub ino: u64,
}

/// 一个目录项的元数据，不跟随符号链接。
#[derive(Clone, Debug)]
pub struct EntryStat {
    /// 条目名。原始字节经有损 UTF-8 转换，见 OQ-04。
    pub name: String,
    /// 条目类型。
    pub kind: EntryKind,
    /// `st_size`，逻辑大小。
    pub size: u64,
    /// `st_blocks`；平台不提供时为 `None`。
    pub blocks: Option<u64>,
    /// `st_nlink`；平台不提供时为 `None`。
    pub nlink: Option<u32>,
    /// `(st_dev, st_ino)`；平台不提供时为 `None`。
    pub inode: Option<InodeKey>,
    /// 条目所在的设备。
    pub dev: DeviceId,
}

/// 单个条目的读取错误。
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct EntryError {
    /// 错误类别。
    pub kind: EntryErrorKind,
    /// 错误说明。
    pub message: String,
    /// 条目是否在读取前消失（`ENOENT` 或 `ENOTDIR`）。
    pub vanished: bool,
}

impl EntryError {
    /// 从一个 I/O 错误构造条目错误，按原始错误码分类。
    pub fn from_io(error: &io::Error) -> Self {
        Self {
            kind: unix::classify_io_error(error),
            message: error.to_string(),
            vanished: unix::is_vanished(error),
        }
    }

    /// 构造一个指定类别的条目错误。
    pub fn new(kind: EntryErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            vanished: false,
        }
    }
}

/// 一个路径的可访问性信息，用于添加监控目录前的校验。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathInfo {
    /// 路径是否存在。
    pub exists: bool,
    /// 是否是目录。
    pub is_dir: bool,
    /// 是否可读。
    pub readable: bool,
    /// 是否是符号链接。
    pub is_symlink: bool,
}

/// 文件系统后端的契约。扫描引擎只依赖这个 trait。
pub trait FsBackend: Send + Sync {
    /// 验证扫描根：存在、是目录、可读。返回根目录的设备号。
    fn stat_root(&self, path: &Path) -> Result<DeviceId, EntryError>;

    /// 查询一个路径的存在性、类型与可访问性。不跟随符号链接。
    fn stat_path(&self, path: &Path) -> Result<PathInfo, EntryError>;

    /// 流式读取一个目录的直接子项。单个条目的元数据取不到时产出 `Err`，不中断整批。
    fn read_dir(
        &self,
        dir: &Path,
    ) -> Result<Box<dyn Iterator<Item = Result<EntryStat, EntryError>> + Send>, EntryError>;

    /// 解析符号链接与 `.`、`..`，返回规范路径。
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;

    /// 两个设备号是否属于同一文件系统。
    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool;
}
