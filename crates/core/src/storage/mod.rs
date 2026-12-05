//! 持久化层：快照的存储、切换、保留策略、子树刷新与恢复。
//!
//! 只负责数据目录里的 SQLite 文件，不访问被监控目录，也不包含业务规则。

pub(crate) mod sqlite;
#[cfg(test)]
mod tests;

use crate::domain::{
    DirRecord, EntryErrorKind, ErrorEntry, ScanOutcome, ScanState, SnapshotMeta, Timestamp, WatchId,
};

/// `watch_state` 表一行的直接映射。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchStatusRecord {
    /// 当前快照 ID。
    pub current_scan_id: Option<i64>,
    /// 上一份快照 ID。
    pub previous_scan_id: Option<i64>,
    /// 最近一次失败或取消的状态。
    pub last_attempt_status: Option<ScanState>,
    /// 最近一次尝试的时间。
    pub last_attempt_at: Option<Timestamp>,
    /// 最近一次尝试的原因。
    pub last_attempt_message: Option<String>,
}

/// 持久化错误。
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// 无法打开或迁移数据库。
    #[error("cannot open or migrate the database: {0}")]
    Open(String),
    /// 数据库文件损坏。
    #[error("database file is corrupt: {0}")]
    Corrupt(String),
    /// 数据库由更新版本的程序创建。
    #[error("database was created by a newer version of DirScope")]
    SchemaTooNew,
    /// 没有可用的迁移脚本。
    #[error("database schema cannot be migrated")]
    CannotMigrate,
    /// 数据库被锁住。
    #[error("database is busy")]
    Busy,
    /// 请求的数据不存在。
    #[error("requested data was not found")]
    NotFound,
    /// SQLite 驱动错误。
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    /// 文件 I/O 错误。
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// 持久化层的契约。
pub trait Store: Send + Sync {
    /// 在一个事务里提交全量扫描并切换当前与上一份快照。
    fn commit_full_scan(
        &self,
        watch_id: &WatchId,
        outcome: &ScanOutcome,
    ) -> Result<SnapshotMeta, StorageError>;

    /// 在一个事务里替换子树并沿祖先链重算合计。
    fn apply_subtree_refresh(
        &self,
        watch_id: &WatchId,
        outcome: &ScanOutcome,
    ) -> Result<SnapshotMeta, StorageError>;

    /// 记录最近一次失败或取消的尝试。时间由调用方经注入的时钟提供。
    fn record_attempt(
        &self,
        watch_id: &WatchId,
        status: ScanState,
        message: Option<&str>,
        at: Timestamp,
    ) -> Result<(), StorageError>;

    /// 删除一个监控目录的全部扫描数据。
    fn delete_watch_data(&self, watch_id: &WatchId) -> Result<(), StorageError>;

    /// 对账：删除清单里已经没有的监控目录的扫描数据，返回删除的份数。
    fn delete_scans_not_in(&self, watch_ids: &[WatchId]) -> Result<u64, StorageError>;

    /// 清空全部业务表。
    fn reset(&self) -> Result<(), StorageError>;

    /// 读取当前与上一份快照。
    fn snapshots(
        &self,
        watch_id: &WatchId,
    ) -> Result<Option<(SnapshotMeta, Option<SnapshotMeta>)>, StorageError>;

    /// 读取监控目录的状态记录。
    fn watch_status(&self, watch_id: &WatchId) -> Result<WatchStatusRecord, StorageError>;

    /// 按路径读取一个目录行。
    fn dir(&self, scan_id: i64, path: &str) -> Result<Option<DirRecord>, StorageError>;

    /// 读取一个目录的直接子目录。
    fn children(&self, scan_id: i64, parent_id: u64) -> Result<Vec<DirRecord>, StorageError>;

    /// 分页读取错误明细。
    fn errors(
        &self,
        scan_id: i64,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<ErrorEntry>, StorageError>;

    /// 按类别统计整份快照的错误，不受分页影响。
    fn error_counts(&self, scan_id: i64) -> Result<Vec<(EntryErrorKind, u32)>, StorageError>;

    /// 读取深度不超过 `max_depth` 的目录行。
    fn directories_up_to_depth(
        &self,
        scan_id: i64,
        max_depth: u32,
    ) -> Result<Vec<DirRecord>, StorageError>;

    /// 快速完整性检查。
    fn integrity_check(&self) -> Result<(), StorageError>;
}
