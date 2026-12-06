# 详细设计：扫描引擎与文件系统抽象

| 项 | 内容 |
|---|---|
| 对应需求 | FR-S-01 至 FR-S-17、FR-E-07、FR-E-10 |
| 关联决策 | [ADR-0006](../decision/0006-no-async-runtime.md)、[ADR-0008](../decision/0008-scan-engine-structure.md)、[ADR-0009](../decision/0009-filesystem-abstraction.md)、[ADR-0020](../decision/0020-top-n-files.md)、[ADR-0022](../decision/0022-symlink-following.md) |
| 位置 | `crates/core/src/fs/`、`crates/core/src/scan/` |
| 前置条件 | oq.md 中标为阻塞 4-2 的问题已解决 |

## 1. 职责与边界

- **输入**：扫描根目录、生效的扫描配置、扫描范围、取消令牌、进度回调。
- **输出**：`ScanOutcome`，其中每个 `DirRecord` 带有界 Top-N；或者 `ScanFatalError`，只有根目录不可访问、被取消、内部错误三种。

扫描引擎不写数据库、不调用界面、不修改任何用户文件。它只读取目录项的元数据，从不打开文件读取内容。

## 2. 文件系统抽象（fs 模块）

| 文件 | 内容 |
|---|---|
| `mod.rs` | `FsBackend` trait、`EntryStat`、`DeviceId`、`EntryError` |
| `real.rs` | `RealFs`：标准库实现，macOS 与 Linux 共用 |
| `mem.rs` | `MemFs`：内存实现，只在测试与基准里使用，通过 core 的 `test-util` feature 导出 |
| `unix.rs` | Unix 元数据的取值细节 |

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind { File, Dir, Symlink, Other }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InodeKey { pub dev: u64, pub ino: u64 }

/// 一个目录项的元数据。不跟随符号链接。
#[derive(Clone, Debug)]
pub struct EntryStat {
    pub name: String,
    pub kind: EntryKind,
    /// `st_size`
    pub size: u64,
    /// `st_blocks`；平台不提供时为 None
    pub blocks: Option<u64>,
    /// `st_nlink`；平台不提供时为 None
    pub nlink: Option<u32>,
    /// `(st_dev, st_ino)`；平台不提供时为 None
    pub inode: Option<InodeKey>,
    /// 所在的设备
    pub dev: DeviceId,
}

/// 符号链接链解析后的目标元数据；环检测不在这里。
#[derive(Clone, Debug)]
pub struct FollowStat {
    pub target: PathBuf,
    pub dev: DeviceId,
    pub inode: InodeKey,
    pub is_dir: bool,
    pub size: u64,
    pub blocks: Option<u64>,
    pub nlink: Option<u32>,
}

#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct EntryError { pub kind: EntryErrorKind, pub message: String }

pub trait FsBackend: Send + Sync {
    /// 验证扫描根：存在、是目录、可读。返回根目录的设备号。
    fn stat_root(&self, path: &Path) -> Result<DeviceId, EntryError>;
    /// 跟随符号链接并返回最终目标的元数据；悬空与循环返回 EntryError。
    fn stat_follow(&self, path: &Path) -> Result<FollowStat, EntryError>;
    /// 流式读取一个目录的直接子项。单个条目的元数据取不到时产出 Err，不中断整批。
    fn read_dir(&self, dir: &Path)
        -> Result<Box<dyn Iterator<Item = Result<EntryStat, EntryError>> + Send>, EntryError>;
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool;
}
```

`RealFs` 的要点：

- 用 `std::fs::read_dir` 逐项读取。`DirEntry::file_type()` 与 `DirEntry::metadata()` 默认不跟随符号链接，保持默认语义。
- `stat_follow` 单独用 `fs::metadata` 跟随链接，并用 `canonicalize` 给出实际 `read_dir` 路径；元数据字段来自 `std::os::unix::fs::MetadataExt`：`size`、`blocks`、`nlink`、`ino`、`dev`。`MemFs` 保存链接目标，支持相对链、悬空与循环的错误返回。fs 层不维护全局 visited，环判定在扫描层。
- 不对条目排序。顺序由文件系统决定，排序是展示时的事。
- 每个常规文件取一次元数据是系统调用的下限，省不掉。
- 设备号取自 `st_dev`。已实测：macOS 上封印的系统卷与数据卷的 `st_dev` 相同，而 `statvfs` 的文件系统 ID 不同。所以 `same_device` 在 macOS 上识别不出 `/` 这一层卷边界。判定集中在这一个方法里，怎么处理见 OQ-16。

## 3. 扫描引擎（scan 模块）

| 文件 | 内容 |
|---|---|
| `mod.rs` | `ScanEngine`、`run` 与处理单个目录的逻辑 |
| `policy.rs` | `ScanPolicy` 的定义，以及从配置合成配置与摘要 |
| `node.rs` | `DirNode` 与节点数组 |
| `queue.rs` | 目录队列深度优先的取放 |
| `progress.rs` | 进度计数与 256 条/50 ms 的节流 |
| `exclude.rs` | 排除规则 |
| `error_class.rs` | 错误码到 `EntryErrorKind` 的映射 |

取消令牌在 `domain/cancel.rs`（`CancelToken`），由服务层与扫描引擎共用。

```rust
pub struct ScanPolicy {
    /// 工作线程数，至少为 1。
    pub jobs: usize,
    pub include_hidden: bool,
    pub follow_symlinks: bool,
    pub same_filesystem: bool,
    pub dedupe_hardlinks: bool,
    /// 是否把目录自身 inode 的块计入直属占用（D-08）。APFS 上目录恒为 0 块，这个开关只在 Linux 上有实际影响。
    pub count_dir_overhead: bool,
    /// 每目录保留的 Top-N 数，默认 10，上限 100（ADR-0020）。
    pub top_files: usize,
    pub exclude: GlobSet,
    pub case_sensitive_exclude: bool,
}

pub struct ScanEngine {
    backend: Arc<dyn FsBackend>,
    policy: ScanPolicy,
}

impl ScanEngine {
    pub fn run(
        &self,
        root: &Path,
        scope: ScanScope,
        cancel: &CancelToken,
        estimate_base: Option<u64>,
        progress: &dyn Fn(ProgressSnapshot),
    ) -> Result<ScanOutcome, ScanFatalError>;
}
```

`DEFAULT_TOP_FILES = 10`，`MAX_TOP_FILES = 100`；`count = 0` 允许关闭 Top-N。`ScanEngine` 使用合成后的 `ScanPolicy.top_files`，不直接读取配置文件（ADR-0020）。

**配置的合成**（`policy.rs`）：全局配置与监控目录的覆盖配置合并成 `ScanPolicy`。覆盖项为 `None` 时取全局值；`exclude` 是全局规则之后追加监控目录的规则。`jobs` 的取值优先级是命令行 `--jobs`、配置文件的 `scan.jobs`、内置默认值 `DEFAULT_JOBS`；配置里的 `0` 表示使用内置默认值。`top_files` 来自全局 `[top_files] count`，不参与 per-watch 覆盖。同一个函数还产出 `config_digest`（design/config.md）。

**扫描期间的目录节点**（`node.rs`）：

```rust
#[derive(Default)]
struct DirNode {
    parent: Option<u32>,
    name: String,
    /// 相对监控目录根的路径。
    path: String,
    depth: u32,
    own: DirOwn,
    totals: DirTotals,
    flags: u8,
    /// 每目录有界候选，连同 inode 一起保留到遍历结束后去重。
    top_files: Vec<TopFileCandidate>,
}
```

节点存放在一个按创建顺序排列的数组里，用下标互相引用。子节点在父节点被处理时创建，所以父节点的下标总小于子节点。聚合结束后，节点数组转换成 `ScanOutcome.dirs`，`dir_id` 就是数组下标。

`TopFileCandidate` 携带 `TopFile` 与可选 `InodeKey`。候选按 allocated size 降序、同大小按 name 升序插入，并立刻截断到 `ScanPolicy.top_files`；遍历结束后再按目录 path 字典序用独立 inode 集合去重，得到最终 `DirRecord.top_files`（ADR-0020）。

## 4. 算法

```
run(root, scope, cancel, estimate_base, progress):
  1  root_dev = backend.stat_root(root)          失败则返回 RootInaccessible
  1a follow_symlinks=true 时 root_inode = backend.stat_follow(子树根目录)；根节点祖先栈=[root_inode]
  2  nodes = [ 根节点（真实路径与祖先栈） ]
  3  jobs = 1：在当前线程运行工作循环，节点数组与目录栈归它独占
     jobs > 1：立刻启动 jobs 个工作线程，共享目录栈与节点数组（见终止协议）
  4  工作循环每 256 条按 50 毫秒节流发一次进度
  5  等待全部工作线程结束，把各线程本地的直属统计、错误与计数并回
  6  finalize_top_files：按目录 path 字典序用独立 inode 集合去重并写回候选
  7  若有致命错误则返回它；若已取消则返回 Cancelled
  8  accounting::aggregate(&mut nodes)
  9  组装 ScanOutcome：errors.total == 0 ? Complete : Incomplete
```

`visit_dir`（处理一个目录）与 `collect_entry`（处理一个条目）各只有一份实现，串行与并行都调用它们，两条路径只差在怎么调度目录、把结果累积在哪里。

**工作循环**（每个工作线程）：

```
loop:
  若已取消或已有致命错误：退出
  取一个目录（见下面的终止协议）；确认没有剩余时退出
  visit_dir：读目录、逐条 collect_entry，结果写进这个线程自己的 DirVisit
  把直属统计与标记写回节点；把新发现的子目录一次性追加进节点数组和目录栈
```

**处理一个目录**：

```
current_path = 节点保存的实际读取路径（普通目录为父路径 + 名称；跟随链接为规范目标路径）
ancestors = 从根到当前目录的 (dev, ino) 栈
match backend.read_dir(current_path):
  Err(e) ->
    ENOENT 或 ENOTDIR：目录在扫描中途消失。标记 INACCESSIBLE，errors_here = 1，记一条错误
    EMFILE 或 ENFILE：退避重试，最多 3 次；仍然失败则登记为致命错误
    其他：标记 INACCESSIBLE，errors_here = 1，记一条错误
  Ok(entries) ->
    每迭代 256 条检查一次取消
    对每个条目执行"处理一个条目"
    单个条目返回 Err 时按错误分类表处理，继续下一个
```

**处理一个条目**：

```
名称以 '.' 开头，且配置不含隐藏条目            -> 跳过
命中排除规则                                    -> own.excluded += 1，跳过
File    -> own.direct_files += 1
           计算 allocated_size，并把这个文件作为有界候选插入当前目录的 Top-N
           若开启去重且 nlink > 1，且这个 inode 已经出现过
                -> hardlink_skipped += 1，跳过大小累加
           own.logical_size += size
           own.allocated_size += blocks × 512；blocks 不存在时加上 size，并置 allocated_is_estimate
Dir     -> own.direct_dirs += 1
           子节点实际读取路径 = 父路径 + 名称；祖先栈加本目录 inode
           若配置限定同一文件系统，且设备号与根不同
                -> 创建子节点并标记 MOUNT_SKIPPED，不入队
           否则创建子节点并入队
Symlink -> own.symlinks += 1
           默认关闭跟随 -> 结束
           stat_follow(link) 失败 -> 记条目错误（悬空、循环、权限等），不 fatal
           目标是目录：
             目标 (dev, ino) 在祖先栈 -> 结束（只计符号链接）
             own.direct_dirs += 1；以链接相对路径建子节点，实际读取路径为规范目标路径
             目标设备与根不同且限定同一文件系统 -> 标记 MOUNT_SKIPPED，不入队
             否则祖先栈加目标 inode 并入队
           目标是文件：
             若限定同一文件系统且目标设备与根不同 -> 结束
             按目标 size/blocks 计入当前目录 own；沿用文件硬链接去重；不增加 direct_files
             符号链接与跟随目标都不进入 Top-N
Other   -> own.others += 1
```

Top-N 候选只在 `Action::CountFile` 分支产生；目录、符号链接与其他条目不会进入候选。跟随链接时，目标文件本身也不进入 Top-N。候选的 hardlink 去重发生在遍历结束后的 `finalize_top_files`，与上面计量合计的 `hardlinks` 集合互不影响。祖先栈按目录复制，兄弟链接指向同一目录不会被误判为环；跨 watch 的别名重复计量仍属已知边界（ADR-0022）。

**终止协议**：串行路径的目录栈是调用线程独占的 `DirQueue`（后进先出，深度优先）。并行路径的栈由一把互斥锁保护，另有一个原子计数 `active` 记录"手里正拿着一个目录的线程数"。

- 线程从栈里取到目录后先把 `active` 加一，等它把子目录全部登记完再减回去。
- 栈空且 `active` 为 0，才算整棵树处理完，线程退出。栈空但 `active` 大于 0 时，别的线程手里还有没登记完的子目录，当前线程小睡 100 微秒后再看。
- 栈空就退出是错的：启动时栈里只有根目录，其余线程会在根目录读完之前全部退出，实际只剩一个线程在干活。
- 第一个致命错误（根目录不可访问、资源耗尽重试失败、无法启动线程）放进一个共享槽，其余线程看到之后尽快退出。出错的线程必须交还 `active`，否则等待的线程永远等不到"全部做完"。
- 线程用 `Builder::spawn_scoped` 立刻启动。`thread::scope` 的 `spawn` 是惰性启动，要等当前线程让出才会真正开始跑。

这条协议保证：最后一个目录处理完之后所有线程都会退出。

## 5. 共享状态与锁

| 状态 | 保护方式 | 访问频率 |
|---|---|---|
| 目录栈 | 互斥锁 | 每个目录两段临界区：取目录一次，登记子目录一次 |
| 节点数组 | 互斥锁 | 每个目录两次：读路径与深度，写回统计并追加子节点 |
| 每目录祖先栈 | 随 `Child` 以 `Arc<Vec<InodeKey>>` 入队，并保存在节点里 | 每个目录一次；兄弟目录不共享可变 visited 集合 |
| 硬链接集合 | 互斥锁保护的哈希集合 | 只有多链接文件才访问 |
| Top-N 独立 inode 集合 | 互斥锁保护的哈希集合 | 遍历结束后按目录 path 顺序访问 |
| 进度计数 | 原子整数 | 每个条目 |
| 当前路径 | 互斥锁，只存各线程最近登记的一个目录 | 每个目录一次 |
| 错误列表与各计数 | 每个线程本地，遍历结束后合并 | 无锁 |
| 取消标志 | 原子布尔 | 每个目录一次，目录项每 256 条一次 |

一个目录节点的直属统计只被处理它的那个线程算，算完在锁内一次写回。节点数组按创建顺序追加，所以父节点总在子节点之前，并行时这个不变量也成立，聚合算法不用变。聚合阶段所有工作线程都已退出，也不需要锁。

## 6. 取消

```rust
pub struct CancelToken(Arc<AtomicBool>);
impl CancelToken { pub fn cancel(&self); pub fn is_set(&self) -> bool; }
```

- 检查点：每个目录开始前；目录项每 256 条；聚合阶段每 4096 个节点。
- `cancel()` 返回"已请求取消"，不表示扫描已停止；服务层在提交前复查令牌，取消后 `run` 返回 `Cancelled`，节点数组整体丢弃，没有任何落库动作（ADR-0028）。
- 取消不再借 `Other("scan cancelled")` 表达，避免根目录路径下被误判为 `RootInaccessible`。
- `run` 的返回要等所有工作线程退出。如果某个线程卡在不返回的系统调用里，`run` 不会返回，扫描占住调度线程，后续排队的扫描要等它。界面操作不受影响。是否接受这一点见 OQ-05。

## 7. 进度

- 计数：已扫描条目数、字节数、错误数，都是原子整数；开始时间在 `run` 入口记录。
- 节流：工作循环每处理 256 条检查一次，距上次发送至少 50 毫秒才发，也就是最多每秒 20 次。串行路径上由工作循环直接调用回调；宽目录因此不会等到扫完才发第一次进度（RV-23）。
- 并行路径上工作线程不调用回调，只登记自己正在处理的目录；发起线程每 2 毫秒检查一次节流，取最近登记的目录发进度。回调因此永远只在一个线程上被调用，服务层不需要 `Sync` 约束。
- 估算：`estimate_base` 是上一份快照的条目数。有它时 `estimate = min(条目数 / estimate_base, 0.99)`；没有时为 `None`。界面给估算值加 `≈`。
- 字节数按分配大小累计。

## 8. 排除规则（exclude.rs）

- 用 globset 构建 `GlobSet`，支持 `*`、`?`、`[...]`、`**`。
- 匹配对象是条目相对监控目录根的路径，目录不带结尾的斜杠。根下的 `node_modules` 匹配 `node_modules`；任意层级的 `node_modules` 匹配 `**/node_modules`。
- 命中目录：整棵子树剪枝，不创建节点，不计入 `direct_dirs`。
- 命中文件或其他条目：跳过。
- 被排除的条目计入父目录的 `own.excluded`，不计入大小与计数，也不算错误。
- 大小写敏感性由 `case_sensitive_exclude` 决定，默认跟随平台（OQ-10）。
- 规则为空时不做匹配。
- 子树刷新沿用同一套规则，因为路径总是相对监控目录根。

## 9. 错误分类（error_class.rs）

| 情形 | 错误码 | 结果 |
|---|---|---|
| 文件条目在扫描中消失 | `ENOENT` | 不算错误：计入 `vanished` |
| 目录在读取前消失 | `ENOENT`、`ENOTDIR` | 目录标记为无法访问，记一条错误（requirement.md 第 4 章） |
| 无法访问 | `EACCES`、`EPERM` | `PermissionDenied` |
| 资源耗尽 | `EMFILE`、`ENFILE`、`ENOMEM` | 目录级：重试后仍失败则为致命错误；条目级：`ResourceExhausted` |
| 其他 | `EIO`、`ENXIO`、`ETIMEDOUT`、`EBUSY`、`ENAMETOOLONG` 等 | `Io` |
| 根目录验证失败 | 任意 | 致命：`RootInaccessible` |

- 错误明细最多保存 `MAX_STORED_ERRORS` 条，超出后只累加 `total` 与 `by_kind`。
- macOS 的隐私保护对受保护目录返回 `EPERM`，走 `PermissionDenied`；已知受保护路径的授权提示是展示派生值，见 ADR-0019。

## 10. 子树扫描

- 扫描根是监控目录路径拼上子树路径。路径必须是监控根下的相对路径：公共入口先做词法检查（空串、绝对路径、`..` 一律拒绝），拼根后再确认规范化路径仍在监控根内；根目录验证失败时返回 `RootInaccessible`，由应用服务决定回退为全量扫描（ADR-0030）。新增公共入口必须复用同一校验函数。
- 节点的 `path` 带上子树路径前缀，`depth` 从子树根的深度开始。
- 硬链接集合只覆盖这棵子树（[ADR-0011](../decision/0011-subtree-refresh-storage.md)）；Top-N 候选与独立 inode 集合也只覆盖这棵子树（ADR-0020）。

## 11. 内存

以下 `maxrss` 基线来自 Phase 5；Top-N 默认每目录最多 10 条候选，上限 100，额外内存随目录数线性增长而不随文件数增长（ADR-0020）。`maxrss` 包含干净映射页、SQLite 页缓存与分配器预留，不等于数据结构的存活堆；口径差别见 OQ-22 与基准报告第 15 章。

实测（[基准报告](../reviews/2026-12-05-benchmark.md)第 13 章）：

| 形态 | 扫描峰值内存 | 折合每个目录 |
|---|---|---|
| 20 万目录（dirs200k） | 105 至 115 MiB | 约 525 至 550 字节 |
| 26 万目录的深树（deep262k） | 约 195 MiB | 约 740 字节 |
| 105 万目录的深树（deep1m） | 770 MiB | 约 740 字节 |

- 堆剖析（基准报告第 15 章，`dirs200k` 扫描中取样）：进程物理占用约 31 MiB、存活分配约 27 MiB，其中 `DirNode` 数组 21.0 MiB（最大单项），每目录路径字符串 3.8 MiB，`read_dir` 的每条目分配只有 1.9 MiB。上表 105 MiB 以上的 `maxrss` 主要是干净映射页与分配器预留，不是处理条目时的临时分配；旧版"其余约 85 MiB 是临时分配"的归因已被堆剖析推翻，不再成立。
- 设计估算是每目录约 280 字节；实测 430 至 480 与 525 至 740 是不同口径（扣基线推算 vs 整进程 `maxrss`），差额来源已查明，见 OQ-22。
- 给节点数组预留容量没有收益，峰值反而升高。
- 2026-12-06 起节点数组直接构造为 `Vec<DirRecord>`，不再有旧版 `DirNode→DirRecord` 转换期的两份数组并存。`DirRecord` 192 字节，统计计数用 `u32`，字节大小保持 `u64`。Top-N 候选留在 `ScanScratch` 旁表；实际路径与祖先栈随待处理目录放在遍历队列里，处理完即释放，不在扫描全程按节点索引留存。
- 百万目录的树保留为已知限制（roadmap.md 的 AR-01），旁表迁移后纯目录深树实测峰值 299 字节/目录、扁平百万 390 字节/目录，低于 ADR-0025 的 A=450。带文件树是另一个量级：10 万目录 × 20 文件、`top_files=10` 实测 1506 字节/目录，对应阈值 B=1680。两者分别验收，见 [ADR-0025](../decision/0025-scan-memory-budget.md)；`maxrss` 读数仍会高于存活堆，二者不是同一把尺。

## 12. 线程数

- 取值优先级：命令行 `scan --jobs`、配置文件的 `scan.jobs`、内置默认值。前两者里的 0 或未给出表示"用下一级"。1 表示串行，不会被默认值覆盖。
- 内置默认值是 4 与逻辑核心数中的较小者（`default_jobs`）。超过 64 的值在加载配置时报错。
- 依据见 [ADR-0015](../decision/0015-bounded-concurrency.md)：三种树形态上 8 线程比串行快 1.69 至 2.33 倍，4 线程不慢于 8 线程；半冷状态下并行也不比串行慢。
- 单核机器上默认值是 1，与串行相同。Linux 上只跑过功能测试，没有做并发基准（验证机是单核）。
- 线程数不影响扫描结果，所以配置摘要不包含它；并行的结果与串行逐目录一致，有测试保证。`top_files` 的保留数量同样不进入摘要，因为它只改变展示候选条数，不改变计量合计。跟随符号链接改变扫描口径，因此进入摘要（ADR-0022）。

测试的形态与用例映射见 design/testing.md。

## 13. 极端宽目录（OQ-07）

单层数十万条目的目录有两种内存风险：一次性装入全部目录项，以及为普通文件条目保存不会用到的路径。当前实现规避了两者：

- `read_dir` 返回迭代器，条目逐个处理；目录项的存活分配不随条目数增长。
- 相对路径只在排除规则非空或条目需要注册为目录节点时生成；普通文件不分配（见 `collect_entry`）。
- 进度与取消在每 256 个条目处检查一次，进度再受 `counter.due()` 节流，避免高频回调拖慢宽目录扫描。
- `follow_symlinks = false` 时目录节点共享根的空祖先栈，不为每个目录分配新的 `Vec<InodeKey>`。

实测读数见 OQ-07 与[基准数据](../reviews/data/2026-12-06-wide-dirs.txt)：20 万条目 0.45 s / 5 MiB，50 万条目 4.50 s / 5 MiB，均不超过 `du` 的 1.1 倍；取消响应 6 ms。
