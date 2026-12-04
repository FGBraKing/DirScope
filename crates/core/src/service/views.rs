//! 视图模型：展示层只读这些结构，不自行推导状态或估算标记。

use crate::accounting::estimate::Estimate;
use crate::accounting::overview::{Delta, DeltaUnavailable, OverviewAggregate};
use crate::domain::{
    DirRecord, EntryErrorKind, ErrorEntry, ProgressSnapshot, ScanState, SnapshotMeta, Timestamp,
    Watch, WatchId, WatchStatus,
};

/// 排序键。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    /// 占用降序。
    #[default]
    SizeDesc,
    /// 占用升序。
    SizeAsc,
    /// 名称升序。
    NameAsc,
    /// 名称降序。
    NameDesc,
    /// 文件数降序。
    FilesDesc,
    /// 文件数升序。
    FilesAsc,
}

/// 总览中的一行。
#[derive(Clone, Debug)]
pub struct WatchView {
    /// 监控条目。
    pub watch: Watch,
    /// 派生显示状态。
    pub status: WatchStatus,
    /// 当前快照的合计。
    pub totals: Option<crate::domain::DirTotals>,
    /// 当前快照的扫描结束时间。
    pub scanned_at: Option<Timestamp>,
    /// 与上一份快照的增减量。
    pub delta: Result<Delta, DeltaUnavailable>,
    /// 估算标记。
    pub estimated: Estimate,
    /// 被哪些监控目录包含。
    pub covered_by: Vec<WatchId>,
    /// 错误总数。
    pub errors_total: u32,
    /// 正在扫描时的进度。
    pub progress: Option<ProgressSnapshot>,
}

/// 总览视图模型。
#[derive(Clone, Debug)]
pub struct OverviewModel {
    /// 各监控目录的行，已按排序键排列。
    pub watches: Vec<WatchView>,
    /// 合计与重叠信息。
    pub aggregate: OverviewAggregate,
}

/// 浏览器中的子目录行。
#[derive(Clone, Debug)]
pub struct ChildRow {
    /// 目录行。
    pub record: DirRecord,
    /// 占父目录合计的比例，分母为零时为 `None`。
    pub percent: Option<f32>,
    /// 合计是否为估算值。
    pub estimated: bool,
}

/// 目录浏览器视图模型。
#[derive(Clone, Debug)]
pub struct DirViewModel {
    /// 所属监控条目。
    pub watch: Watch,
    /// 当前路径。
    pub path: String,
    /// 当前目录行。
    pub dir: DirRecord,
    /// 直接子目录行。
    pub children: Vec<ChildRow>,
    /// 直属占用字节数。
    pub own_bytes: u64,
    /// 直属占用占父目录的比例。
    pub own_percent: Option<f32>,
    /// 当前快照元数据。
    pub snapshot: SnapshotMeta,
    /// 快照是否陈旧。
    pub stale: bool,
}

/// 监控目录详情。
#[derive(Clone, Debug)]
pub struct WatchDetails {
    /// 监控条目。
    pub watch: Watch,
    /// 派生显示状态。
    pub status: WatchStatus,
    /// 当前快照。
    pub current: Option<SnapshotMeta>,
    /// 上一份快照。
    pub previous: Option<SnapshotMeta>,
}

/// 错误列表的一页。
#[derive(Clone, Debug)]
pub struct ErrorPage {
    /// 本页明细。
    pub entries: Vec<ErrorEntry>,
    /// 错误总数。
    pub total: u32,
    /// 按类型计数。
    pub by_kind: Vec<(EntryErrorKind, u32)>,
}

/// 一个监控目录的报告。
#[derive(Clone, Debug)]
pub struct WatchReport {
    /// 监控条目。
    pub watch: Watch,
    /// 当前快照。
    pub snapshot: Option<SnapshotMeta>,
    /// 按深度截断的目录行。
    pub dirs: Vec<DirRecord>,
}

/// 报告视图模型。
#[derive(Clone, Debug)]
pub struct Report {
    /// 生成时间。
    pub generated_at: Timestamp,
    /// 各监控目录的报告。
    pub watches: Vec<WatchReport>,
}

/// 一次扫描的结果摘要。
#[derive(Clone, Debug)]
pub struct CommitSummary {
    /// 快照 ID。
    pub scan_id: i64,
    /// 监控目录。
    pub watch_id: WatchId,
    /// 扫描状态。
    pub status: ScanState,
    /// 扫描范围。
    pub scope: crate::domain::ScanScope,
    /// 根的合计。
    pub totals: crate::domain::DirTotals,
    /// 错误总数。
    pub errors_total: u32,
    /// 扫描耗时。
    pub duration: std::time::Duration,
}
