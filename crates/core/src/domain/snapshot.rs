//! 目录统计记录、目录标记位与快照元数据。

use super::{ScanState, Timestamp, WatchId};

/// 一个目录的直属统计：只含它自己这一层的条目。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirOwn {
    /// 直属条目的逻辑大小之和。
    pub logical_size: u64,
    /// 直属条目的分配大小之和。
    pub allocated_size: u64,
    /// 直属文件数。
    pub direct_files: u64,
    /// 直属子目录数。
    pub direct_dirs: u64,
    /// 直属符号链接数。
    pub symlinks: u64,
    /// 直属的其他类型条目数。
    pub others: u64,
    /// 被排除规则跳过的条目数。
    pub excluded: u64,
    /// 这一层无法访问的条目数。
    pub errors_here: u32,
}

/// 一个目录及其全部后代的合计。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirTotals {
    /// 逻辑大小合计。
    pub logical_size: u64,
    /// 分配大小合计。
    pub allocated_size: u64,
    /// 文件总数。
    pub total_files: u64,
    /// 目录总数，含自身。
    pub total_dirs: u64,
    /// 子树内无法访问的条目总数。
    pub subtree_errors: u32,
}

impl DirTotals {
    /// 由直属统计初始化合计。
    ///
    /// `total_dirs` 取 0：子目录数由聚合阶段从子节点累加，节点自身另加 1。
    /// 若这里取 `direct_dirs`，再累加子节点就会把每个子目录计两次。
    pub fn from_own(own: DirOwn) -> Self {
        Self {
            logical_size: own.logical_size,
            allocated_size: own.allocated_size,
            total_files: own.direct_files,
            total_dirs: 0,
            subtree_errors: own.errors_here,
        }
    }
}

impl std::ops::AddAssign for DirTotals {
    fn add_assign(&mut self, other: Self) {
        self.logical_size = self.logical_size.saturating_add(other.logical_size);
        self.allocated_size = self.allocated_size.saturating_add(other.allocated_size);
        self.total_files = self.total_files.saturating_add(other.total_files);
        self.total_dirs = self.total_dirs.saturating_add(other.total_dirs);
        self.subtree_errors = self.subtree_errors.saturating_add(other.subtree_errors);
    }
}

/// 目录行的标记位。
pub mod dir_flags {
    /// 这个目录自身无法读取。
    pub const INACCESSIBLE: u8 = 1 << 0;
    /// 这是挂载点，按配置跳过。
    pub const MOUNT_SKIPPED: u8 = 1 << 1;
    /// 合计里含局部刷新的数据，是估算值。
    pub const TOTALS_PARTIAL: u8 = 1 << 2;
}

/// 聚合后一个目录的完整统计，对应 `dir_stats` 表的一行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirRecord {
    /// 在一份快照内唯一，监控目录的根是 0。
    pub dir_id: u64,
    /// 父节点的 `dir_id`，根是 `None`。
    pub parent_id: Option<u64>,
    /// 目录名。
    pub name: String,
    /// 相对监控目录根的深度，根是 0。
    pub depth: u32,
    /// 相对监控目录根的路径，根是空字符串。
    pub path: String,
    /// 直属统计。
    pub own: DirOwn,
    /// 合计统计。
    pub totals: DirTotals,
    /// 标记位，取 `dir_flags` 中各值的按位或。
    pub flags: u8,
    /// 该目录被扫描的时间。
    pub scanned_at: Timestamp,
}

/// 一份已提交快照的元数据，对应 `scans` 表的一行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotMeta {
    /// 快照标识。
    pub scan_id: i64,
    /// 所属监控目录。
    pub watch_id: WatchId,
    /// `Complete` 或 `Incomplete`。
    pub status: ScanState,
    /// 扫描开始时间。
    pub started_at: Timestamp,
    /// 扫描结束时间。
    pub finished_at: Timestamp,
    /// 监控目录根的合计。
    pub totals: DirTotals,
    /// 扫描过程中消失的文件数。
    pub vanished: u64,
    /// 被跳过的硬链接数。
    pub hardlink_skipped: u64,
    /// 被跳过的硬链接字节数。
    pub hardlink_skipped_bytes: u64,
    /// 错误总数。
    pub errors_total: u32,
    /// 生效扫描配置的摘要。
    pub config_digest: String,
    /// 自上次全量扫描以来做过子树刷新的次数。
    pub partial_refresh_count: u32,
    /// 最近一次子树刷新的时间。
    pub last_partial_at: Option<Timestamp>,
}
