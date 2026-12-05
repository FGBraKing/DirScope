//! 条目错误分类、错误列表与扫描的致命错误。

use std::collections::BTreeMap;

/// 条目级错误的类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryErrorKind {
    /// 权限不足。
    PermissionDenied,
    /// 一般 I/O 错误。
    Io,
    /// 资源耗尽，例如句柄不足。
    ResourceExhausted,
    /// 其他错误。
    Other,
}

/// 一条条目级错误。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorEntry {
    /// 出错条目的路径。
    pub path: String,
    /// 错误类别。
    pub kind: EntryErrorKind,
    /// 错误说明。
    pub message: String,
}

/// 每次扫描最多保存的错误明细条数。
pub const MAX_STORED_ERRORS: usize = 1000;

/// 一次扫描的错误汇总。明细最多保存 [`MAX_STORED_ERRORS`] 条，超出后只累加计数。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErrorList {
    /// 错误明细。
    pub entries: Vec<ErrorEntry>,
    /// 错误总数，含未保存明细的部分。
    pub total: u32,
    /// 按类别统计的错误数。
    pub by_kind: BTreeMap<EntryErrorKind, u32>,
}

/// 构建 [`ErrorList`]：明细最多保存 `MAX_STORED_ERRORS` 条，超出后只累加计数。
#[derive(Debug, Default)]
pub struct ErrorListBuilder {
    entries: Vec<ErrorEntry>,
    total: u32,
    by_kind: BTreeMap<EntryErrorKind, u32>,
}

impl ErrorListBuilder {
    /// 记录一条错误。
    pub fn push(&mut self, kind: EntryErrorKind, message: &str) {
        self.total = self.total.saturating_add(1);
        *self.by_kind.entry(kind).or_insert(0) += 1;
        if self.entries.len() < MAX_STORED_ERRORS {
            self.entries.push(ErrorEntry {
                path: String::new(),
                kind,
                message: message.to_owned(),
            });
        }
    }

    /// 记录一条带路径的错误。
    pub fn push_at(&mut self, path: &str, kind: EntryErrorKind, message: &str) {
        self.total = self.total.saturating_add(1);
        *self.by_kind.entry(kind).or_insert(0) += 1;
        if self.entries.len() < MAX_STORED_ERRORS {
            self.entries.push(ErrorEntry {
                path: path.to_owned(),
                kind,
                message: message.to_owned(),
            });
        }
    }

    /// 错误总数。
    pub fn total(&self) -> u32 {
        self.total
    }

    /// 并入另一个构建器的结果。明细上限同样生效：装不下的明细只计入总数与分类计数。
    pub fn merge(&mut self, other: Self) {
        self.total = self.total.saturating_add(other.total);
        for (kind, count) in other.by_kind {
            *self.by_kind.entry(kind).or_insert(0) += count;
        }
        for entry in other.entries {
            if self.entries.len() < MAX_STORED_ERRORS {
                self.entries.push(entry);
            }
        }
    }

    /// 组装为 `ErrorList`。
    pub fn into_list(self) -> ErrorList {
        ErrorList {
            entries: self.entries,
            total: self.total,
            by_kind: self.by_kind,
        }
    }
}

/// 中止一次扫描的致命错误。这类错误不提交，旧快照保持不变。
#[derive(Debug, thiserror::Error)]
pub enum ScanFatalError {
    /// 根目录不存在、不是目录或不可读。
    #[error("root directory is not accessible: {0}")]
    RootInaccessible(String),
    /// 扫描被取消。
    #[error("scan cancelled")]
    Cancelled,
    /// 扫描内部错误。
    #[error("internal error: {0}")]
    Internal(String),
}
