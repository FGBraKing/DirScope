//! Normalization and validation of user-supplied paths.

use std::env;
use std::path::{Component, Path, PathBuf};

use crate::domain::WatchId;
use crate::fs::{FsBackend, PathInfo};

/// Path validation result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathCheck {
    /// Absolute path for display after normalization.
    pub normalized: PathBuf,
    /// Whether the path exists.
    pub exists: bool,
    /// Whether it is a directory.
    pub is_dir: bool,
    /// Whether it is readable.
    pub readable: bool,
    /// Whether it is a symbolic link.
    pub is_symlink: bool,
    /// Canonical path, available only when the path exists.
    pub canonical: Option<PathBuf>,
    /// Same path as an existing watch directory.
    pub duplicate_of: Option<WatchId>,
    /// Existing watch directories that contain this path.
    pub covered_by: Vec<WatchId>,
    /// Existing watch directories contained by this path.
    pub covers: Vec<WatchId>,
}

/// Perform string-level normalization only: expand `~`, convert relative paths to absolute paths, and clean up `.`, `..`, and duplicate separators.
/// Does not access the file system.
pub fn normalize(input: &str) -> PathBuf {
    let expanded = expand_tilde(input);
    let path = PathBuf::from(&expanded);
    let base = if path.is_absolute() {
        path
    } else {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(path)
    };
    clean_path(&base)
}

fn expand_tilde(input: &str) -> String {
    if input == "~" || input.starts_with("~/") {
        match env::var_os("HOME") {
            Some(home) => {
                let home = home.to_string_lossy();
                format!("{}{}", home.trim_end_matches('/'), &input[1..])
            }
            None => input.to_owned(),
        }
    } else {
        input.to_owned()
    }
}

fn clean_path(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => result.push(prefix.as_os_str()),
            Component::RootDir => result.push(Path::new("/")),
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            Component::Normal(part) => result.push(part),
        }
    }
    result
}

/// Check whether the path segments of `outer` are a prefix of those of `inner`, indicating containment.
fn contains_path(outer: &Path, inner: &Path) -> bool {
    let outer_parts: Vec<_> = outer.components().collect();
    let inner_parts: Vec<_> = inner.components().collect();
    outer_parts.len() < inner_parts.len()
        && outer_parts
            .iter()
            .zip(inner_parts.iter())
            .all(|(a, b)| a == b)
}

/// Validate a path through `FsBackend` and compare it with existing watch directories for duplicates and overlap.
pub fn check_path(
    backend: &dyn FsBackend,
    input: &str,
    existing: &[(WatchId, PathBuf)],
) -> PathCheck {
    let normalized = normalize(input);
    let info: PathInfo = match backend.stat_path(&normalized) {
        Ok(info) => info,
        // Insufficient permissions mean the path exists but its metadata cannot be read; do not treat it as "does not exist".
        Err(error) if error.kind == crate::domain::EntryErrorKind::PermissionDenied => PathInfo {
            exists: true,
            is_dir: false,
            readable: false,
            is_symlink: false,
        },
        Err(_) => PathInfo {
            exists: false,
            is_dir: false,
            readable: false,
            is_symlink: false,
        },
    };
    let canonical = if info.exists {
        backend.canonicalize(&normalized).ok()
    } else {
        None
    };

    let mut duplicate_of = None;
    let mut covered_by = Vec::new();
    let mut covers = Vec::new();
    let identity = canonical.as_deref().unwrap_or(&normalized);
    for (id, other_path) in existing {
        if identity == other_path.as_path() {
            duplicate_of = Some(id.clone());
        } else if contains_path(other_path, identity) {
            covered_by.push(id.clone());
        } else if contains_path(identity, other_path) {
            covers.push(id.clone());
        }
    }

    PathCheck {
        normalized,
        exists: info.exists,
        is_dir: info.is_dir,
        readable: info.readable,
        is_symlink: info.is_symlink,
        canonical,
        duplicate_of,
        covered_by,
        covers,
    }
}
