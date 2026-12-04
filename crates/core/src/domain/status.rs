//! 界面显示的派生状态。

use super::{ScanState, SnapshotMeta, Timestamp};

/// 由协调器状态、路径可访问性与快照共同派生的显示状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayStatus {
    /// 已入队。
    Queued,
    /// 正在扫描。
    Running,
    /// 路径当前不可访问。
    Missing,
    /// 从未扫描。
    NeverScanned,
    /// 快照陈旧。
    Stale,
    /// 上次扫描不完整。
    Incomplete,
    /// 上次扫描完整。
    Complete,
}

/// 最近一次失败或取消的尝试记录。
#[derive(Clone, Debug)]
pub struct AttemptRecord {
    /// `Failed` 或 `Cancelled`。
    pub status: ScanState,
    /// 尝试发生的时间。
    pub at: Timestamp,
    /// 失败原因。
    pub message: Option<String>,
}

/// 一个监控目录当前的显示状态。
#[derive(Clone, Debug)]
pub struct WatchStatus {
    /// 派生后的显示状态。
    pub display: DisplayStatus,
    /// 最近一次失败或取消，可能没有。
    pub last_attempt: Option<AttemptRecord>,
    /// 当前用于展示的快照，可能没有。
    pub data_from: Option<SnapshotMeta>,
}
