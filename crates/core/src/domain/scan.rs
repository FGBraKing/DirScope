//! 扫描状态、扫描范围、扫描结果与进度快照。

use std::path::PathBuf;

use super::{DirRecord, ErrorList, Timestamp};

/// 一个监控目录的扫描状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanState {
    /// 从未扫描。
    NeverScanned,
    /// 已入队，等待扫描。
    Queued,
    /// 正在扫描。
    Running,
    /// 扫描完整完成。
    Complete,
    /// 扫描完成但有条目级错误。
    Incomplete,
    /// 扫描失败。
    Failed,
    /// 扫描被取消。
    Cancelled,
}

/// 一次扫描的范围。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanScope {
    /// 整个监控目录。
    Full,
    /// 监控目录下的子树，`path` 是相对监控目录根的路径，不能为空。
    Subtree { path: String },
}

/// 一次扫描的完整结果。
#[derive(Clone, Debug)]
pub struct ScanOutcome {
    /// 扫描范围。
    pub scope: ScanScope,
    /// 只会是 `Complete` 或 `Incomplete`。
    pub status: ScanState,
    /// 扫描开始时间。
    pub started_at: Timestamp,
    /// 扫描结束时间。
    pub finished_at: Timestamp,
    /// 扫描范围的根在第一个，`dir_id` 为 0；之后按创建顺序排列。
    pub dirs: Vec<DirRecord>,
    /// 条目级错误。
    pub errors: ErrorList,
    /// 扫描过程中消失的文件数，不算错误。
    pub vanished: u64,
    /// 被跳过的硬链接数。
    pub hardlink_skipped: u64,
    /// 被跳过的硬链接的逻辑字节数。
    pub hardlink_skipped_bytes: u64,
    /// 平台不提供分配块数时为 true，此时分配大小等于逻辑大小。
    pub allocated_is_estimate: bool,
    /// 生效扫描配置的摘要。
    pub config_digest: String,
}

/// 进度的只读快照。
#[derive(Clone, Debug)]
pub struct ProgressSnapshot {
    /// 已处理的条目数。
    pub entries: u64,
    /// 已处理的字节数。
    pub bytes: u64,
    /// 已遇到的错误数。
    pub errors: u64,
    /// 扫描开始时间。
    pub started_at: Timestamp,
    /// 当前正在处理的路径。
    pub current_path: PathBuf,
    /// 估算的完成比例，只在有上一份快照时存在。
    pub estimate: Option<f32>,
}
