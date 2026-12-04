//! 条目分类：只按条目类型判定，隐藏与排除规则由扫描引擎在分类之前处理。

use crate::fs::{EntryKind, EntryStat};

/// 条目的计数动作。
// 变体名沿用 design/accounting.md 的契约，统一保留 Count 前缀。
#[allow(clippy::enum_variant_names)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// 计入 `direct_files` 与大小。
    CountFile,
    /// 计入 `direct_dirs` 与目录自身 inode 的块。
    CountDir,
    /// 计入 `symlinks`，不计大小。
    CountSymlink,
    /// 计入 `others`，不计大小。
    CountOther,
}

/// 按条目类型分类。
pub fn classify(entry: &EntryStat) -> Action {
    match entry.kind {
        EntryKind::File => Action::CountFile,
        EntryKind::Dir => Action::CountDir,
        EntryKind::Symlink => Action::CountSymlink,
        EntryKind::Other => Action::CountOther,
    }
}
