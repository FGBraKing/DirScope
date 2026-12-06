# 详细设计：应用服务

| 项 | 内容 |
|---|---|
| 对应需求 | FR-W 系列、FR-O 系列、FR-E 系列、FR-S-07、FR-S-10、FR-S-13、FR-K-03 |
| 关联决策 | [ADR-0006](../decision/0006-no-async-runtime.md)、[ADR-0008](../decision/0008-scan-engine-structure.md)、[ADR-0011](../decision/0011-subtree-refresh-storage.md)、[ADR-0020](../decision/0020-top-n-files.md)、[ADR-0021](../decision/0021-history-snapshots-and-trend.md) |
| 位置 | `crates/core/src/service/` |

## 1. 职责与结构

service 是展示层唯一的入口。它持有配置、清单、存储、文件系统后端与扫描协调器，把它们编排成用例。

| 文件 | 内容 |
|---|---|
| `mod.rs` | `AppPaths`、`ServiceError` 等类型；`Clock` 与相关实现从 `domain::time` 重新导出 |
| `app.rs` | `AppService` 的构造、清单与扫描用例 |
| `queries.rs` | `AppService` 的查询与维护用例 |
| `inner.rs` | 内部状态与实际扫描执行器 |
| `coordinator.rs` | 扫描协调器 |
| `views.rs` | 视图模型的拼装 |

```rust
pub struct AppService { inner: Arc<Inner> }

struct Inner {
    config: AppConfig,
    watchlist: RwLock<Vec<Watch>>,
    paths: AppPaths,
    store: Arc<dyn Store>,
    fs: Arc<dyn FsBackend>,
    clock: Arc<dyn Clock>,
    coordinator: ScanCoordinator,
}
```

`AppService` 是可克隆、可跨线程的轻量句柄，界面与命令行各自持有一份。

`Clock` 定义在 `domain::time`，是只有 `now()` 一个方法的 trait。生产用系统时钟，测试用固定时钟；`scan` 与 `storage` 也从这里取时间，因此不反向依赖 `service`。界面的快照测试因此不会因为时间变化而不稳定。

## 2. 用例清单

| ID | 用例 | 方法 | 输出 | 错误 | 需求 |
|---|---|---|---|---|---|
| UC-01 | 校验路径 | `check_path` | `PathCheck` | 无 | FR-W-05 |
| UC-02 | 添加监控目录 | `add_watch` | `Watch` | 不存在、不是目录、不可读、重复 | FR-W-01、FR-W-06 |
| UC-03 | 移除监控目录 | `remove_watch` | 无 | 找不到条目 | FR-W-02 |
| UC-04 | 列出监控目录 | `watches` | `Vec<Watch>` | 无 | FR-W-03 |
| UC-05 | 监控目录详情（含有界历史） | `watch_details` | `WatchDetails`（`history` 新→旧，最多 `history.retain` 份） | 找不到条目 | FR-W-04、FR-D-05、FR-O-09 |
| UC-06 | 入队扫描 | `enqueue_scan`、`enqueue_all` | 入队的条目 | 找不到条目、已在扫描 | FR-S-10、FR-O-05、FR-O-06、FR-E-07 |
| UC-07 | 取消扫描 | `cancel`、`cancel_all` | 是否取消成功 | 无 | FR-S-07 |
| UC-08 | 订阅扫描事件 | `subscribe` | 事件接收端 | 无 | FR-S-08 |
| UC-09 | 同步扫描 | `scan_blocking` | `CommitSummary` | UC-06 的错误，加致命扫描错误 | FR-K-01 |
| UC-10 | 总览数据 | `overview` | `OverviewModel` | 无 | FR-O 系列 |
| UC-11 | 浏览器数据 | `explorer` | `DirViewModel` | 找不到条目、没有快照、路径不在快照里 | FR-E-02 至 FR-E-09 |
| UC-12 | 错误列表 | `errors` | `ErrorPage` | 找不到条目、没有快照 | FR-E-09 |
| UC-13 | 报告 | `report` | `Report` | 找不到条目 | FR-K-01 |
| UC-14 | 对账 | `reconcile` | 删除的扫描份数 | 清单不可用 | FR-D-08 |
| UC-15 | 重置缓存 | `reset_cache` | 无 | 存储错误 | FR-D-08 |
| UC-16 | 扫描状态 | `active_scans` | 各监控目录的进度 | 无 | FR-O-07 |
| UC-17 | Top-N 大文件 | `top_files` | `Vec<TopFile>` | 没有快照、路径不在快照里 | FR-E-12、FR-K-01 |

## 3. 接口草图

```rust
impl AppService {
    pub fn open(paths: AppPaths, overrides: RunOverrides)
        -> Result<(AppService, Vec<Warning>), ServiceError>;

    // 监控清单
    pub fn check_path(&self, input: &str) -> PathCheck;
    pub fn add_watch(&self, input: &str) -> Result<Watch, ServiceError>;
    pub fn remove_watch(&self, id: &WatchId, keep_data: bool) -> Result<(), ServiceError>;
    pub fn watches(&self) -> Vec<Watch>;
    /// `path` 是 Top-N 所属目录；总览传空字符串表示 watch 根，浏览器传当前 path。
    pub fn watch_details(&self, id: &WatchId, path: &str) -> Result<WatchDetails, ServiceError>;

    // 扫描
    pub fn enqueue_scan(&self, id: &WatchId, scope: ScanScope) -> Result<(), ServiceError>;
    pub fn enqueue_all(&self) -> Vec<WatchId>;
    pub fn cancel(&self, id: &WatchId) -> bool;
    pub fn cancel_all(&self);
    pub fn active_scans(&self) -> Vec<(WatchId, Option<ProgressSnapshot>)>;
    pub fn subscribe(&self) -> Receiver<ScanEvent>;
    pub fn scan_blocking(&self, id: &WatchId, scope: ScanScope, jobs: Option<usize>,
                         progress: &mut dyn FnMut(ProgressSnapshot))
        -> Result<CommitSummary, ServiceError>;
    pub fn shutdown(&self, timeout: Duration) -> bool;

    // 查询
    pub fn overview(&self, sort: SortKey) -> OverviewModel;
    pub fn explorer(&self, id: &WatchId, path: &str, sort: SortKey)
        -> Result<DirViewModel, ServiceError>;
    pub fn top_files(&self, id: &WatchId, path: &str, limit: usize)
        -> Result<Vec<TopFile>, ServiceError>;
    pub fn errors(&self, id: &WatchId, offset: u32, limit: u32)
        -> Result<ErrorPage, ServiceError>;
    pub fn report(&self, id: Option<&WatchId>, depth: u32) -> Result<Report, ServiceError>;

    // 维护
    pub fn reconcile(&self) -> Result<u64, ServiceError>;
    pub fn reset_cache(&self) -> Result<(), ServiceError>;
}
```

`RunOverrides` 是命令行传入的覆盖项：配置文件、数据目录与并发度。只给出数据目录时，配置文件与清单也定位到数据目录（规则见 [config.md](./config.md) 第 2 章）。

## 4. 启动

`AppService::open` 依次执行：

1. 加载配置与清单。
2. 打开存储：迁移，然后跑一次 `quick_check`。TUI 与普通 CLI 子命令用 `AppService::open_deferred_check` 跳过整库检查，前者首帧后在后台执行（[ADR-0023](../decision/0023-deferred-integrity-check.md)），后者只在 `dirscope check` 中同步执行（[ADR-0024](../decision/0024-cli-deferred-check.md)）。
3. 清单加载成功时做启动对账，删除孤儿扫描。
4. 构造扫描协调器。路径可访问性不在启动时缓存，见第 6 章与 [ADR-0014](../decision/0014-path-accessibility.md)。

返回的告警列表交给展示层。

## 5. 扫描协调器（coordinator.rs）

职责：保证同一个监控目录同一时刻只有一个扫描，把"刷新全部"串行化，汇聚进度事件，转发取消。

```rust
pub enum ScanEvent {
    Progress { watch_id: WatchId, progress: ProgressSnapshot },
    Finished { watch_id: WatchId, result: Result<CommitSummary, String> },
}

pub struct CommitSummary {
    pub scan_id: i64,
    pub watch_id: WatchId,
    pub status: ScanState,          // Complete 或 Incomplete
    pub scope: ScanScope,
    pub totals: DirTotals,
    pub errors_total: u32,
    pub duration: Duration,
}
```

内部状态由一把互斥锁保护：

| 字段 | 内容 |
|---|---|
| `queue` | 待扫描的 `(WatchId, ScanScope)` 队列 |
| `active` | 当前正在进行的扫描：监控目录、范围、取消令牌、开始时间 |
| `progress` | 各监控目录最近一次进度 |
| `queued_or_running` | 已入队或正在进行的监控目录集合 |
| `tx` | 事件发送端 |

**线程**：只有队列非空时才存在一个调度线程。它取出队首任务后，自己在上面同步执行扫描（扫描内部再按 `jobs` 开工作线程），所以调度线程同时也是扫描线程。队列排空后线程退出。

**一个扫描的执行顺序**：

1. 取文件锁 `<data_dir>/locks/<watch_id>.lock`，用 `File::try_lock()`。取不到说明另一个进程正在扫描它，直接发 `Finished` 报"已在扫描中"。
2. 重新计算 `canonical_path` 并写回清单。
3. 合成 `ScanPolicy`，构造 `ScanEngine`，调用 `run`，进度回调把事件发进通道。
4. `run` 成功后调用 storage：全量用 `commit_full_scan(watch_id, outcome, config.history.retain)`，子树用 `apply_subtree_refresh`（不产生新快照，不做保留清理）。保留份数只在全量提交时传入，主列表 delta 仍由 `watch_state.current/previous` 决定（ADR-0021）。
5. 把这次尝试的结果记入 `watch_state`，刷新路径可访问性的缓存。
6. 发 `Finished`，释放文件锁。

**回退规则**：子树刷新时，`run` 返回根目录不可访问，或提交返回 `NotFound`，就改为全量扫描重新入队。只回退一次。

**失败路径**：全量扫描的 `run` 返回根目录不可访问时，记录"最近一次尝试失败"并发 `Finished` 报错。旧快照不受影响，路径标记为不可访问。

**取消**：

- 任务还在队列里：从队列移除，发 `Finished` 报已取消。
- 任务正在进行：置取消令牌。`run` 返回 `Cancelled` 后记录最近一次尝试并发 `Finished`。

**关闭**：`shutdown` 取消全部任务、清空队列，然后等待调度线程，最多等 `timeout`。超时就不再等待（OQ-05），返回 `false`。

## 6. 路径可访问性

不维护缓存（[ADR-0014](../decision/0014-path-accessibility.md)）。`derive_status` 在每次查询时用规范路径判断可访问性，跟随符号链接；失联状态立即反映在总览里，并且不参与合计。元数据调用发生在服务层，不在界面线程上。病态挂载上可能阻塞，接受为已知限制（OQ-05）。

## 7. 视图模型（views.rs）

```rust
pub enum SortKey { SizeDesc, SizeAsc, NameAsc, NameDesc, FilesDesc, FilesAsc }

pub struct WatchView {
    pub watch: Watch,
    pub status: WatchStatus,
    pub totals: Option<DirTotals>,
    pub scanned_at: Option<Timestamp>,
    pub delta: Result<Delta, DeltaUnavailable>,
    pub estimated: Estimate,
    /// 被哪些监控目录包含。
    pub covered_by: Vec<WatchId>,
    pub errors_total: u32,
    pub progress: Option<ProgressSnapshot>,
}

pub struct OverviewModel {
    pub watches: Vec<WatchView>,
    pub aggregate: OverviewAggregate,
}

pub struct ChildRow {
    pub record: DirRecord,
    /// 占父目录合计的比例，分母为零时为 None。
    pub percent: Option<f32>,
    pub estimated: bool,
}

pub struct DirViewModel {
    pub watch: Watch,
    pub path: String,
    pub dir: DirRecord,
    pub children: Vec<ChildRow>,
    /// 直属占用及其占比。
    pub own_bytes: u64,
    pub own_percent: Option<f32>,
    pub snapshot: SnapshotMeta,
    pub stale: bool,
    /// 当前目录的 Top-N。
    pub top_files: Vec<TopFile>,
}
```

拼装规则：

- **总览**：对每个监控目录派生显示状态（design/domain-model.md 第 7 章），取当前快照的合计与扫描时间，计算增减量与重叠关系，再按 `SortKey` 排序。正在扫描的目录保留旧数据并带上进度。
- **浏览器**：读取当前目录的行与直接子目录的行，计算每个子目录占父目录的比例，按 `SortKey` 排序。直属占用由 accounting 计算。当前目录的 Top-N 用 `top_files(current.scan_id, dir.dir_id, config.top_files.count)` 读取，并放入 `DirViewModel.top_files`。
- **详情**：`watch_details(id, path)` 把传入 path 记入 `WatchDetails.top_files_path`，并从当前快照读取该目录 Top-N；同时调用 `snapshot_history(id, config.history.retain)` 填充 `WatchDetails.history`（新→旧）。总览打开详情传 watch 根，也就是空 path；浏览器打开详情传当前 path。这是一次性读取：界面打开弹层时取数据，扫描事件只刷新总览与浏览器缓存，不会重取详情（ADR-0021）。
- **Top-N 查询**：`top_files(id, path, limit)` 先从当前快照定位目录，再按 `seq` 顺序读取最多 `limit` 条；没有快照或路径不在快照里时返回 `ServiceError`。
- **估算标记的传播**：当前快照做过局部刷新时，带 `TOTALS_PARTIAL` 的行标记为估算；平台不提供分配大小时，所有分配大小都标记为估算。
- **不在清单里的路径**：浏览器只能进入当前快照里存在的路径。路径在快照里不存在时返回"路径不在快照里"，界面退到最近仍然存在的祖先。

其余三个输出类型：

| 类型 | 内容 |
|---|---|
| `WatchDetails` | 监控条目、生效的覆盖配置、显示状态、当前与上一份快照的元数据、有界历史 `history`（新→旧），以及 `top_files_path` 与该目录的 `top_files` |
| `ErrorPage` | 一页错误明细、错误总数、按类型的计数 |
| `Report` | 生成时间，以及每个监控目录的合计与按深度截断的目录列表；CLI 按需补上各目录的 Top-N |

## 8. 维护用例

| 用例 | 行为 |
|---|---|
| `reconcile` | 清单可用时，删除清单里已经没有的监控目录的扫描数据；清单不可用时跳过并返回错误 |
| `reset_cache` | 调用 storage 的 `reset`，清空仍然可用的缓存 |

数据库损坏到打不开时，服务根本构造不出来，走另一条路：core 导出一个不经过服务的独立函数 `recover_corrupt_database`，见 design/persistence.md 第 8 节。

## 9. 错误汇总

```rust
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error(transparent)] Config(#[from] ConfigError),
    #[error(transparent)] Watchlist(#[from] WatchlistError),
    #[error(transparent)] Scan(#[from] ScanFatalError),
    #[error(transparent)] Storage(#[from] StorageError),
    #[error("{0} is already being scanned")] AlreadyScanning(WatchId),
    #[error("invalid argument: {0}")] InvalidArgument(String),
    #[error("{0}")] Message(String),
}
```

`WatchlistError` 的变体对应路径校验的四种失败：不存在、不是目录、不可读、重复。`ServiceError` 提供到退出码的映射，命令行直接使用（design/cli.md）。
