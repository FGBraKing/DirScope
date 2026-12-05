//! Real filesystem backend based on the standard library, shared by macOS and Linux.

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::unix::entry_stat;
use super::{DeviceId, EntryError, EntryStat, FollowStat, FsBackend, InodeKey, PathInfo};

/// Filesystem backend based on `std::fs`.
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
        // The contract requires the root to be readable; open it once to avoid missing cases such as ACLs that permission-bit checks would overlook.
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
            // A directory needs read permission to be listed; a file only needs metadata access.
            readable: meta.permissions().mode() & 0o444 != 0,
            is_symlink: meta.file_type().is_symlink(),
        })
    }

    fn stat_follow(&self, path: &Path) -> Result<FollowStat, EntryError> {
        let meta = fs::metadata(path).map_err(|error| EntryError::from_io(&error))?;
        let target = fs::canonicalize(path).map_err(|error| EntryError::from_io(&error))?;
        Ok(FollowStat {
            target,
            dev: DeviceId(meta.dev()),
            inode: InodeKey {
                dev: meta.dev(),
                ino: meta.ino(),
            },
            is_dir: meta.is_dir(),
            size: meta.len(),
            blocks: Some(meta.blocks()),
            nlink: u32::try_from(meta.nlink()).ok(),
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
        // OQ-16: Compare only st_dev, accepting the limitation that macOS cannot identify volume boundaries.
        a == b
    }
}
