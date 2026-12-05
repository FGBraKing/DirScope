# 详细设计：扫描引擎与文件系统抽象

| 项 | 内容 |
|---|---|
| 对应需求 | FR-S-01 至 FR-S-17、FR-E-07、FR-E-10 |
| 关联决策 | [ADR-0006](../decision/0006-no-async-runtime.md)、[ADR-0008](../decision/0008-scan-engine-structure.md)、[ADR-0009](../decision/0009-filesystem-abstraction.md) |
| 位置 | `crates/core/src/fs/`、`crates/core/src/scan/` |
| 前置条件 | oq.md 中标为阻塞 4-2 的问题已解决 |

## 1. 职责与边界

- **输入**：扫描根目录、生效的扫描配置、扫描范围、取消令牌、进度回调。
- **输出**：`ScanOutcome`；或者 `ScanFatalError`，只有根目录不可访问、被取消、内部错误三种。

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

#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct EntryError { pub kind: EntryErrorKind, pub message: String }

pub trait FsBackend: Send + Sync {
    /// 验证扫描根：存在、是目录、可读。返回根目录的设备号。
    fn stat_root(&self, path: &Path) -> Result<DeviceId, EntryError>;
    /// 流式读取一个目录的直接子项。单个条目的元数据取不到时产出 Err，不中断整批。
    fn read_dir(&self, dir: &Path)
        -> Result<Box<dyn Iterator<Item = Result<EntryStat, EntryError>> + Send>, EntryError>;
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool;
}
```

`RealFs` 的要点：

- 用 `std::fs::read_dir` 逐项读取。`DirEntry::file_type()` 与 `DirEntry::metadata()` 都不跟随符号链接，正好是需要的语义。
- 元数据字段来自 `std::os::unix::fs::MetadataExt`：`size`、`blocks`、`nlink`、`ino`、`dev`。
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
    pub same_filesystem: bool,
    pub dedupe_hardlinks: bool,
    /// 是否把目录自身 inode 的块计入直属占用（D-08）。APFS 上目录恒为 0 块，这个开关只在 Linux 上有实际影响。
    pub count_dir_overhead: bool,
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

**配置的合成**（`policy.rs`）：全局配置与监控目录的覆盖配置合并成 `ScanPolicy`。覆盖项为 `None` 时取全局值；`exclude` 是全局规则之后追加监控目录的规则。`jobs` 的取值优先级是命令行 `--jobs`、配置文件的 `scan.jobs`、内置默认值 `DEFAULT_JOBS`；配置里的 `0` 表示使用内置默认值。同一个函数还产出 `config_digest`（design/config.md）。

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
}
```

节点存放在一个按创建顺序排列的数组里，用下标互相引用。子节点在父节点被处理时创建，所以父节点的下标总小于子节点。聚合结束后，节点数组转换成 `ScanOutcome.dirs`，`dir_id` 就是数组下标。

## 4. 算法

```
run(root, scope, cancel, estimate_base, progress):
  1  root_dev = backend.stat_root(root)          失败则返回 RootInaccessible
  2  nodes = [ 根节点 ]
  3  pending = 1
  4  串行路径在当前线程运行工作循环；5-1 才加入 jobs 个工作线程
  5  工作循环每 256 条按 50 毫秒节流发一次进度
  6  等待全部工作线程结束（串行路径即当前线程）
  7  若有致命错误则返回它；若已取消则返回 Cancelled
  8  accounting::aggregate(&mut nodes)
  9  组装 ScanOutcome：errors.total == 0 ? Complete : Incomplete
```

**工作循环**（每个工作线程）：

```
loop:
  若已取消或已有致命错误：退出
  取任务（见下面的终止协议）；没有剩余任务时退出
  处理这个目录
```

**处理一个目录**：

```
current_path = 这个目录的绝对路径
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
           若开启去重且 nlink > 1，且这个 inode 已经出现过
                -> hardlink_skipped += 1，跳过大小累加
           own.logical_size += size
           own.allocated_size += blocks × 512；blocks 不存在时加上 size，并置 allocated_is_estimate
Dir     -> own.direct_dirs += 1
           若配置限定同一文件系统，且设备号与根不同
                -> 创建子节点并标记 MOUNT_SKIPPED，不入队
           否则创建子节点并入队
Symlink -> own.symlinks += 1
Other   -> own.others += 1
```

**终止协议**（`queue.rs`）：队列状态由一把互斥锁保护，含就绪队列、未完成目录数 `pending`、致命错误槽；另有一个条件变量。

- 初始 `pending = 1`（根）。每创建一个子目录，`pending += 1`；每处理完一个目录，`pending -= 1`。
- 工作线程取不到任务且 `pending > 0` 时，在条件变量上等待。
- `pending` 降到 0 时通知所有线程，线程醒来后发现没有任务，退出。

这条协议保证：最后一个目录处理完之后所有线程都会退出，不需要外部计数。

## 5. 共享状态与锁

| 状态 | 保护方式 | 访问频率 |
|---|---|---|
| 目录队列 | 互斥锁加条件变量 | 每个目录两次 |
| 节点数组 | 互斥锁 | 每个目录一次（追加子节点） |
| 硬链接集合 | 互斥锁保护的哈希集合 | 只有多链接文件才访问 |
| 进度计数 | 原子整数 | 每个条目 |
| 当前路径 | 互斥锁 | 每个目录一次 |
| 错误列表 | 互斥锁 | 每条错误一次 |
| 取消标志 | 原子布尔 | 每个目录一次，目录项每 256 条一次 |

一个目录节点的直属统计只被处理它的那个线程写，不需要锁。聚合阶段所有工作线程都已退出，也不需要锁。

## 6. 取消

```rust
pub struct CancelToken(Arc<AtomicBool>);
impl CancelToken { pub fn cancel(&self); pub fn is_set(&self) -> bool; }
```

- 检查点：每个目录开始前；目录项每 256 条；聚合阶段每 4096 个节点。
- 取消后 `run` 返回 `Cancelled`，节点数组整体丢弃，没有任何落库动作。
- `run` 的返回要等所有工作线程退出。如果某个线程卡在不返回的系统调用里，`run` 不会返回，扫描占住调度线程，后续排队的扫描要等它。界面操作不受影响。是否接受这一点见 OQ-05。

## 7. 进度

- 计数：已扫描条目数、字节数、错误数，都是原子整数；开始时间在 `run` 入口记录。
- 节流：工作循环每处理 256 条检查一次，距上次发送至少 50 毫秒才发，也就是最多每秒 20 次。串行路径上由工作循环直接调用回调；宽目录因此不会等到扫完才发第一次进度（RV-23）。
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
- macOS 的隐私保护对受保护目录返回 `EPERM`，走 `PermissionDenied`。

## 10. 子树扫描

- 扫描根是监控目录路径拼上子树路径。根目录验证失败时返回 `RootInaccessible`，由应用服务决定回退为全量扫描。
- 节点的 `path` 带上子树路径前缀，`depth` 从子树根的深度开始。
- 硬链接集合只覆盖这棵子树（[ADR-0011](../decision/0011-subtree-refresh-storage.md)）。

## 11. 内存分析

| 项 | 估算 | 说明 |
|---|---|---|
| 每个目录节点 | 约 280 字节【经验值】 | 含名称与路径的平均长度 |
| 100 万文件对应的典型目录树 | 10 万到 20 万个目录，约 28 到 56 MB | 假设目录数远小于文件数 |
| 极端情况：100 万个目录 | 约 280 MB | 已知风险 RA-01，基准用"多目录"形态覆盖 |
| 硬链接集合 | 只记录 `nlink > 1` 的文件 | 没有多链接文件时为零 |
| 错误明细 | 最多 1000 条 | |

目录项流式处理，不保留在内存里，所以宽目录不影响内存，只影响处理单个目录的时间。

## 12. 实施顺序

1. **串行路径**：`jobs = 1`，在调用线程上跑工作循环。完成内存实现与真实实现的全部功能测试。
2. **多工作线程**：5-1 的第一次尝试（两版原型均无收益）已作废，原因是原型自身的两处缺陷（线程惰性启动、栈空即退出）。重做的原型在 `exp/concurrency` 分支：`visit_dir` 与 `collect_entry` 是条目逻辑的唯一实现，串行与并行只差调度方式与累积位置；三种形态上 8 线程 1.69 至 2.33 倍（OQ-01、V-07）。`dev` 上仍是串行，是否并入待业主决定。
3. 并入之前：把配置里的 `scan.jobs` 接到引擎（现在只有命令行 `--jobs` 生效），定默认值，补 Linux 上的小规模验证。100 万条目档推迟。

测试的形态与用例映射见 design/testing.md。
