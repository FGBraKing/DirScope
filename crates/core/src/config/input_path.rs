//! 用户输入路径的规范化与校验。

use std::env;
use std::path::{Component, Path, PathBuf};

use crate::domain::WatchId;
use crate::fs::{FsBackend, PathInfo};

/// 路径校验结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathCheck {
    /// 规范化之后用于展示的绝对路径。
    pub normalized: PathBuf,
    /// 路径是否存在。
    pub exists: bool,
    /// 是否是目录。
    pub is_dir: bool,
    /// 是否可读。
    pub readable: bool,
    /// 是否是符号链接。
    pub is_symlink: bool,
    /// 规范路径，仅当存在时可得。
    pub canonical: Option<PathBuf>,
    /// 与现有监控目录路径相同。
    pub duplicate_of: Option<WatchId>,
    /// 被哪些现有监控目录包含。
    pub covered_by: Vec<WatchId>,
    /// 包含哪些现有监控目录。
    pub covers: Vec<WatchId>,
}

/// 只做字符串层面的规范化：展开 `~`，相对路径转绝对路径，清理 `.`、`..` 与重复分隔符。
/// 不访问文件系统。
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

/// 判断 `outer` 的路径段是否是 `inner` 的前缀，即包含关系。
fn contains_path(outer: &Path, inner: &Path) -> bool {
    let outer_parts: Vec<_> = outer.components().collect();
    let inner_parts: Vec<_> = inner.components().collect();
    outer_parts.len() < inner_parts.len()
        && outer_parts
            .iter()
            .zip(inner_parts.iter())
            .all(|(a, b)| a == b)
}

/// 通过 `FsBackend` 校验路径，并与现有监控目录比较重复与重叠关系。
pub fn check_path(
    backend: &dyn FsBackend,
    input: &str,
    existing: &[(WatchId, PathBuf)],
) -> PathCheck {
    let normalized = normalize(input);
    let info: PathInfo = match backend.stat_path(&normalized) {
        Ok(info) => info,
        // 权限不足说明路径存在，只是读不到元数据；不能当成"不存在"。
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
