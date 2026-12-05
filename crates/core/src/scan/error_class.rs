//! 扫描层的错误决策：哪些错误致命、哪些算条目消失、哪些需要重试。

use crate::domain::EntryErrorKind;
use crate::fs::EntryError;

/// 文件条目在扫描中消失：不算错误。
pub(crate) fn entry_vanished(error: &EntryError) -> bool {
    error.vanished
}

/// 目录在读取前消失：仍需标为无法访问。
pub(crate) fn dir_vanished(error: &EntryError) -> bool {
    error.vanished
}

/// 资源耗尽：目录级退避重试，条目级记为错误。
pub(crate) fn exhausted(error: &EntryError) -> bool {
    error.kind == EntryErrorKind::ResourceExhausted
}
