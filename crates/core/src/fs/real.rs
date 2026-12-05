//! 标准库实现的真实文件系统后端，macOS 与 Linux 共用。

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::unix::entry_stat;
use super::{DeviceId, EntryError, EntryStat, FsBackend, PathInfo};

/// 基于 `std::fs` 的文件系统后端。
#[derive(Clone, Copy, Debug, Default)]
pub struct RealFs;

impl FsBackend for RealFs {
    fn stat_root(&self, path: &Path) -> Result<DeviceId, EntryError> {
        let meta = fs::symlink_metadata(path).map_err(|e| EntryError::from_io(&e))?;
        if !meta.is_dir() {
            return Err(EntryError::new(
                crate::domain::EntryErrorKind::Io,
                format!("not a directory: {}", path.display()),
            ));
        }
        // 契约要求根目录可读；实际打开一次，避免权限位判断漏掉 ACL 等情况。
        fs::read_dir(path).map_err(|e| EntryError::from_io(&e))?;
        Ok(DeviceId(meta.dev()))
    }

    fn stat_path(&self, path: &Path) -> Result<PathInfo, EntryError> {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(PathInfo {
                    exists: false,
                    is_dir: false,
                    readable: false,
                    is_symlink: false,
                });
            }
            Err(error) => return Err(EntryError::from_io(&error)),
        };
        Ok(PathInfo {
            exists: true,
            is_dir: meta.is_dir(),
            // 目录至少要有读权限才能列出；文件只需能取元数据。
            readable: meta.permissions().mode() & 0o444 != 0,
            is_symlink: meta.file_type().is_symlink(),
        })
    }

    fn read_dir(
        &self,
        dir: &Path,
    ) -> Result<Box<dyn Iterator<Item = Result<EntryStat, EntryError>> + Send>, EntryError> {
        let entries = fs::read_dir(dir).map_err(|e| EntryError::from_io(&e))?;
        Ok(Box::new(entries.map(|item| match item {
            Ok(entry) => {
                let meta = entry.metadata().map_err(|e| EntryError::from_io(&e))?;
                let name = entry.file_name().to_string_lossy().into_owned();
                Ok(entry_stat(name, &meta))
            }
            Err(e) => Err(EntryError::from_io(&e)),
        })))
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        fs::canonicalize(path)
    }

    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool {
        // OQ-16：只比较 st_dev，接受 macOS 上卷边界识别不出的限制。
        a == b
    }
}
