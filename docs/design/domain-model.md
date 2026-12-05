# 详细设计：领域模型

| 项 | 内容 |
|---|---|
| 对应需求 | FR-W、FR-D、FR-O-07、NFR-R 系列 |
| 关联决策 | [ADR-0003](../decision/0003-history-snapshot-scope.md)、[ADR-0008](../decision/0008-scan-engine-structure.md)、[ADR-0011](../decision/0011-subtree-refresh-storage.md)、[ADR-0020](../decision/0020-top-n-files.md) |
| 位置 | `crates/core/src/domain/` |

## 1. 模块划分

| 文件 | 内容 |
|---|---|
| `watch.rs` | 监控条目与覆盖配置 |
| `scan.rs` | 扫描状态、扫描范围、扫描结果、进度 |
| `snapshot.rs` | 目录统计记录、Top-N 文件记录、快照元数据 |
| `status.rs` | 界面上显示的派生状态 |
| `error.rs` | 条目错误分类与扫描的致命错误 |
| `time.rs` | `Timestamp`：固定格式 RFC 3339 时间点的表示与序列化 |

domain 不依赖 core 的其他任何模块。

## 2. 监控条目（watch.rs）

```rust
/// 监控清单条目的稳定标识，UUID v4 的 32 位十六进制形式。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WatchId(String);

/// 监控清单里的一个条目。
#[derive(Clone, Debug)]
pub struct Watch {
    pub id: WatchId,
    /// 用户添加时的绝对路径，用于展示，之后不再改动。
    pub path: PathBuf,
    /// 规范化后的路径，用于判断重复与重叠。
    pub canonical_path: PathBuf,
    pub overrides: WatchOverrides,
    pub added_at: Timestamp,
}

/// 每个监控目录对全局配置的覆盖。None 表示沿用全局配置。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchOverrides {
    pub exclude: Vec<String>,
    pub same_filesystem: Option<bool>,
    pub include_hidden: Option<bool>,
    pub dedupe_hardlinks: Option<bool>,
}
```

规则：

- `path` 由用户输入展开 `~`、转成绝对路径得到，不解析符号链接。
- `canonical_path` 在添加时和每次扫描开始时重新计算，结果写回清单。它只用于判断重复与重叠，不用于展示。macOS 上它会带回 `/private` 这类前缀，这是不拿它展示的原因。
- 用户路径本身是符号链接时，扫描仍沿 `path` 进入。根目录这一次符号链接解析是允许的，子树内部的符号链接一律不跟随。

## 3. 扫描状态与范围（scan.rs）

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanState {
    NeverScanned, Queued, Running, Complete, Incomplete, Failed, Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanScope {
    Full,
    /// 相对监控目录根的路径，不能是空字符串。
    Subtree { path: String },
}
```

七个状态的含义见 spec.md §1.2。其中只有两类会落库：

- 快照的状态：`Complete` 或 `Incomplete`。
- 最近一次尝试的结果：`Failed` 或 `Cancelled`，附带时间与原因。

`Queued` 与 `Running` 只存在于进程内的扫描协调器里（design/service.md）。把失败与取消的最近一次尝试落库，是为了重启之后仍然能提示"上次为什么没有新数据"。

## 4. 目录统计（snapshot.rs）

```rust
/// 一个目录的直属统计：只含它自己这一层的条目。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirOwn {
    pub logical_size: u64,
    pub allocated_size: u64,
    pub direct_files: u64,
    pub direct_dirs: u64,
    pub symlinks: u64,
    pub others: u64,
    /// 被排除规则跳过的条目数。
    pub excluded: u64,
    /// 这一层无法访问的条目数。
    pub errors_here: u32,
}

/// 一个目录及其全部后代的合计。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirTotals {
    pub logical_size: u64,
    pub allocated_size: u64,
    pub total_files: u64,
    pub total_dirs: u64,
    /// 子树内无法访问的条目总数。
    pub subtree_errors: u32,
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

/// 一个直属常规文件的 Top-N 记录，对应 `top_files` 表的一行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopFile {
    /// 相对所属目录的文件名。
    pub name: String,
    /// 用于排序和默认展示的分配大小。
    pub allocated_size: u64,
    /// 同时保留的逻辑大小。
    pub logical_size: u64,
}

/// 聚合后一个目录的完整统计，对应 `dir_stats` 表的一行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirRecord {
    /// 在一份快照内唯一，监控目录的根是 0。
    pub dir_id: u64,
    pub parent_id: Option<u64>,
    pub name: String,
    pub depth: u32,
    /// 相对监控目录根的路径，根是空字符串。
    pub path: String,
    pub own: DirOwn,
    pub totals: DirTotals,
    pub flags: u8,
    pub scanned_at: Timestamp,
    /// 有界 Top-N，按 allocated size 降序、同大小按 name 升序。
    pub top_files: Vec<TopFile>,
}
```

说明：

- **直属占用**是推导量，不单独存储：`直属占用 = totals − Σ 直接子目录的 totals`。
- **无法读取的目录仍然有一行**：`own` 全为零，`errors_here` 为 1，带 `INACCESSIBLE`。这样它既能出现在父目录的列表里，父目录的 `subtree_errors` 也能正确累加。
- **被跳过的挂载点**同样有一行，带 `MOUNT_SKIPPED`。它计入父目录的 `direct_dirs`，不计入任何大小。

## 5. 扫描结果与进度（scan.rs、error.rs）

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryErrorKind { PermissionDenied, Io, ResourceExhausted, Other }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorEntry {
    pub path: String,
    pub kind: EntryErrorKind,
    pub message: String,
}

/// 每次扫描最多保存的错误明细条数。
pub const MAX_STORED_ERRORS: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErrorList {
    /// 明细最多 `MAX_STORED_ERRORS` 条，超出后只累加计数。
    pub entries: Vec<ErrorEntry>,
    pub total: u32,
    pub by_kind: BTreeMap<EntryErrorKind, u32>,
}

/// 一次扫描的完整结果。
#[derive(Clone, Debug)]
pub struct ScanOutcome {
    pub scope: ScanScope,
    /// 只会是 `Complete` 或 `Incomplete`。
    pub status: ScanState,
    pub started_at: Timestamp,
    pub finished_at: Timestamp,
    /// 扫描范围的根在第一个，`dir_id` 为 0；之后按创建顺序排列。
    pub dirs: Vec<DirRecord>,
    pub errors: ErrorList,
    /// 扫描过程中消失的文件数，不算错误。
    pub vanished: u64,
    pub hardlink_skipped: u64,
    pub hardlink_skipped_bytes: u64,
    /// 平台不提供分配块数时为 true，此时分配大小等于逻辑大小。
    pub allocated_is_estimate: bool,
    /// 生效扫描配置的摘要。
    pub config_digest: String,
}

/// 进度的只读快照。
#[derive(Clone, Debug)]
pub struct ProgressSnapshot {
    pub entries: u64,
    pub bytes: u64,
    pub errors: u64,
    pub started_at: Timestamp,
    pub current_path: PathBuf,
    /// 估算的完成比例，只在有上一份快照时存在。
    pub estimate: Option<f32>,
}

#[derive(Debug, thiserror::Error)]
pub enum ScanFatalError {
    #[error("root directory is not accessible: {0}")]
    RootInaccessible(String),
    #[error("scan cancelled")]
    Cancelled,
    #[error("internal error: {0}")]
    Internal(String),
}
```

`ScanOutcome.dirs` 的顺序保证：任意节点的父节点排在它前面。聚合算法依赖这一点（不变量 I-2）。每个 `DirRecord.top_files` 是本次扫描的有界 Top-N；目录与符号链接不进入该列表。

## 6. 快照元数据（snapshot.rs）

```rust
/// 一份已提交快照的元数据，对应 `scans` 表的一行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotMeta {
    pub scan_id: i64,
    pub watch_id: WatchId,
    /// `Complete` 或 `Incomplete`。
    pub status: ScanState,
    pub started_at: Timestamp,
    pub finished_at: Timestamp,
    /// 监控目录根的合计。
    pub totals: DirTotals,
    pub vanished: u64,
    pub hardlink_skipped: u64,
    pub hardlink_skipped_bytes: u64,
    pub errors_total: u32,
    pub config_digest: String,
    /// 自上次全量扫描以来做过子树刷新的次数。
    pub partial_refresh_count: u32,
    pub last_partial_at: Option<Timestamp>,
}
```

## 7. 界面显示状态的派生（status.rs）

展示层看到的不是存储状态，而是派生结果。

```rust
pub enum DisplayStatus { Queued, Running, Missing, NeverScanned, Stale, Incomplete, Complete }

pub struct AttemptRecord {
    /// `Failed` 或 `Cancelled`。
    pub status: ScanState,
    pub at: Timestamp,
    pub message: Option<String>,
}

pub struct WatchStatus {
    pub display: DisplayStatus,
    pub last_attempt: Option<AttemptRecord>,
    /// 当前用于展示的快照，可能没有。
    pub data_from: Option<SnapshotMeta>,
}
```

派生规则按顺序判断，命中即止：

| 顺序 | 条件 | 显示状态 | 展示的数据 |
|---|---|---|---|
| 1 | 协调器里有这个监控目录的排队任务 | `Queued` | 旧快照 |
| 2 | 协调器里有正在进行的扫描 | `Running`，附进度 | 旧快照，并标注是旧数据 |
| 3 | 路径当前不可访问 | `Missing` | 旧快照（若有），注明扫描时间，不计入合计 |
| 4 | 没有任何快照 | `NeverScanned` | 无 |
| 5 | 有快照，距今超过阈值 | `Stale` | 当前快照 |
| 6 | 快照状态为 `Incomplete` | `Incomplete` | 当前快照，附错误数 |
| 7 | 其余 | `Complete` | 当前快照 |

最近一次尝试是 `Failed` 且晚于当前快照时，在状态旁附上失败原因。

## 8. 不变量

| ID | 不变量 | 由谁保证 | 怎么验证 |
|---|---|---|---|
| I-1 | 对任何目录，五个合计字段都等于自身直属值加直接子目录合计之和 | accounting 的聚合 | 单元测试与随机树测试 |
| I-2 | `ScanOutcome.dirs` 中任意节点的下标大于它的父节点 | scan 的节点创建顺序 | 聚合测试断言 |
| I-3 | `dir_id` 在一份快照内唯一，监控目录的根是 0 | scan 分配，storage 在子树刷新时接着分配 | 持久化测试 |
| I-4 | `path` 等于父节点的 `path` 加 `/` 加 `name`，根是空字符串 | scan 与 storage 共同维护 | 持久化测试 |
| I-5 | `ScanOutcome.status` 只在错误总数为零时是 `Complete` | scan | 扫描测试 |
| I-6 | 带 `TOTALS_PARTIAL` 的行，其合计是估算值 | storage 的子树刷新 | 持久化测试 |
| I-7 | 快照一旦提交就不再变化，子树刷新是唯一的例外 | storage 的事务边界 | 持久化测试 |
| I-8 | 每目录 Top-N 不超过配置数，按 allocated size 降序、同大小按 name 升序；独立 inode 去重后允许少于 N 且不回补 | scan 的有界候选与遍历后去重 | 扫描与持久化测试 |

## 9. 时间

`Timestamp` 表示 UTC 时间点，内部用带纳秒精度的整数，序列化为固定格式的 RFC 3339（9 位小数）。固定格式保证字典序等于时间序，数据库里按文本排序就是按时间排序。
