# DirScope 架构设计

| 项 | 内容 |
|---|---|
| 状态 | v0.2，已确认（2026-12-05） |
| 日期 | 2026-12-05 |
| 对应阶段 | task.md §12 Phase 3：架构设计 |
| 关联文档 | [requirement.md](./requirement.md)、[spec.md](./spec.md)、[decision/](./decision/README.md)、[design/](./design/README.md) |

## 0. 文档定位

本文回答"**系统由哪些部分组成、边界在哪里、数据怎么流动**"。

- 决策的理由在 decision/，这里只给结论和索引。
- 实现细节在 design/，这里只给结构。
- 对外可观察的行为在 spec.md，这里不重复。
- 类型名与模块名以本文和 design/domain-model.md 为准，其他文档引用时不得另起名字。

## 1. 架构目标与约束

质量属性的优先级，冲突时按这个顺序取舍：

1. **正确**：计量口径一致，失败不破坏已有数据。
2. **响应**：后台扫描不影响界面操作。
3. **轻量**：内存只随目录数增长，不随文件数增长。
4. **简单**：组件少、依赖少、线程模型直观。
5. **可扩展**：未来的特性有接入点，但不必现在实现。

由需求导出的硬约束：

| ID | 约束 | 来源 |
|---|---|---|
| C1 | 单进程运行，离线可用，对用户文件只读 | intent.md；NFR-S 系列 |
| C2 | 展示层不接触文件系统与数据库，只通过应用服务 | task.md §7；FR-K-03 |
| C3 | 扫描在后台进行，界面持续可操作 | FR-S-09；NFR-P-03 |
| C4 | 扫描结果整体提交，失败与取消不改动旧结果 | FR-S-13；NFR-R-01 |
| C5 | 内存只随目录数增长 | FR-S-01；NFR-M-02 |
| C6 | 不引入异步运行时、远程服务、内嵌浏览器 | intent.md；[ADR-0006](./decision/0006-no-async-runtime.md) |
| C7 | 平台差异收敛在一个模块 | [ADR-0002](./decision/0002-target-platforms.md) |

## 2. 架构总览

```
+------------------------------+   +------------------------------+
| cli crate                    |   | tui crate                    |
| binary: dirscope             |   | event loop, key routing      |
| args, output, wiring, exit   |   | views, overlays, rendering   |
+--------------+---------------+   +--------------+---------------+
               |                                |
               +----------------+---------------+
                                |   only via application service
                                v
+----------------------------------------------------------------------------+
| core crate                                                                 |
|                                                                            |
|  service      use cases: watchlist, scan coordination, snapshot queries   |
|  ---------    --------------------------------------------------------    |
|  config       storage          scan               accounting              |
|  TOML files   SQLite store     traversal          pure functions          |
|  (read/write) (transactions)   concurrency        classify, aggregate     |
|                               cancel, progress   dedupe, estimates         |
|  ---------    --------------------------------------------------------    |
|  domain       shared types and errors (no dependencies)                   |
+--------------------------+-------------------------------------------------+
                           |   the only module that touches platform APIs
                           v
+----------------------------------------------------------------------------+
| fs           FsBackend trait -> RealFs (production) | MemFs (tests)         |
+----------------------------------------------------------------------------+
```

三层职责：

- **展示层**（cli、tui）：把用户输入翻译成对应用服务的调用，把返回的视图模型渲染出来。不含任何业务规则。
- **应用层**（core 的 service、config、storage、scan、accounting、domain）：全部业务规则与数据。
- **平台访问层**（core 的 fs）：唯一读取用户目录元数据的入口，也是平台差异的唯一落点。

## 3. 组件与边界

对应 task.md §7 的八个逻辑组件：

| 逻辑组件 | 落点 | 职责 | 可以依赖 | 不允许 |
|---|---|---|---|---|
| CLI 层 | crates/cli | 解析参数；输出文本或 JSON；装配各组件；映射退出码 | tui、core | 访问用户目录或数据库；包含业务规则 |
| TUI 层 | crates/tui | 事件循环、键位路由、视图与弹层、渲染 | core 的 service 与 domain | 访问用户目录或数据库；包含计量逻辑 |
| 应用服务层 | core::service | 编排用例：清单管理、扫描协调、快照与 Top-N 查询、维护 | config、storage、scan、accounting、domain | 依赖 cli 或 tui 的类型 |
| 配置层 | core::config | 加载、校验、默认值；清单的读写与原子写入 | domain | 包含业务规则 |
| 持久化层 | core::storage | `Store` trait 的 SQLite 实现：事务、迁移、保留策略 | domain | 包含业务规则 |
| 扫描引擎 | core::scan | 遍历、有界并发、每目录有界 Top-N 候选、取消、进度、排除规则、错误分类 | fs、accounting、domain | 写数据库；调用界面 |
| 存储计量层 | core::accounting | 纯函数：条目分类、自底向上聚合、硬链接去重、估算标记、总览合计 | domain | 任何 I/O |
| 文件系统抽象层 | core::fs | `FsBackend` trait，真实与内存两种实现 | 平台 API | 包含业务逻辑 |
| （共用内核） | core::domain | 监控条目、扫描状态、目录统计、快照、错误类型 | 无 | 依赖 core 的其他模块 |

两个 trait 是边界上的契约：

- `FsBackend`：扫描引擎与文件系统之间（[ADR-0009](./decision/0009-filesystem-abstraction.md)）。
- `Store`：应用服务与持久化之间（[ADR-0007](./decision/0007-persistence-engine.md)）。

规则：

1. 只有 `core::fs` 调用读取用户目录元数据的平台 API。
2. 只有 `core::config` 与 `core::storage` 访问数据目录。config 用标准库读写自己的两个配置文件，这不属于对用户目录的访问。
3. `accounting` 不做 I/O，可以脱离真实文件系统做单元测试。
4. `scan` 只产出结果与事件，不知道结果是给界面看还是写进数据库。
5. core 不依赖任何展示层 crate；依赖方向固定为 cli → tui → core。
6. 两个展示层之间不共享代码，只共享 core 提供的类型。

工程结构：

```
dirscope/
├─ Cargo.toml          workspace
├─ crates/
│  ├─ core/            dirscope-core
│  │  └─ src/
│  │     ├─ lib.rs
│  │     ├─ domain/    领域模型与错误类型
│  │     ├─ fs/        文件系统抽象
│  │     ├─ scan/      扫描引擎
│  │     ├─ accounting/ 存储计量
│  │     ├─ storage/   持久化
│  │     ├─ config/    配置
│  │     └─ service/   应用服务
│  ├─ tui/             dirscope-tui
│  └─ cli/             dirscope（二进制）
└─ docs/
```

每个模块内部的文件划分见 design/ 下对应的文档。

## 4. 关键数据流

### 4.1 启动

1. cli 解析参数，确定配置目录与数据目录（design/config.md）。
2. config 加载 `config.toml` 与 `watchlist.toml`，校验并补默认值。
3. storage 打开数据库并执行迁移，跑一次快速完整性检查；TUI 延后到首帧后在后台跑（[ADR-0023](./decision/0023-deferred-integrity-check.md)），普通 CLI 子命令跳过，只有 `dirscope check` 同步跑完（[ADR-0024](./decision/0024-cli-deferred-check.md)）。未提交的扫描从不落库，所以启动时没有东西需要清理。
4. service 做一次对账：删除清单里已经不存在的监控目录所对应的扫描数据。
5. cli 装配 `AppService`。没有子命令就交给 tui 启动界面；有子命令就同步执行。

配置或清单损坏时，第 2 步失败：界面给出弹层提示并阻止扫描，但不删除任何数据。

### 4.2 全量扫描（界面上按 `R` 或 `r`）

1. tui 调用 `enqueue_scan(watch_id, Full)`。
2. service 检查这个监控目录是否已在扫描：查进程内的登记表，再取数据目录下的文件锁。通过后创建取消令牌，把任务排进队列。
3. service 的调度线程取出任务，在后台线程上调用扫描引擎。
4. scan 通过 fs 逐目录读取条目；每个条目交给 accounting 分类，并累加到所属目录的直属统计；多链接文件再查硬链接集合，常规文件同时进入该目录的有界 Top-N 候选。
5. scan 经 service 提供的通道发送进度事件，每秒最多 20 次。
6. 遍历结束后，accounting 自底向上聚合，得到 `ScanOutcome`。
7. scan 线程调用 storage 的 `commit_full_scan`：一个事务里写入新快照与各目录 `top_files`、切换当前与上一份、清理更早的。
8. service 通知 tui"已提交"；tui 丢弃该监控目录的界面缓存并重新读取总览。

第 2 步到第 8 步期间，界面读到的始终是旧快照。

### 4.3 浏览导航

1. tui 调用 `explorer(watch_id, path, sort)`。
2. service 向 storage 读取当前目录的行、直接子目录的行与当前目录 Top-N，在服务层排序。
3. service 拼装 `DirViewModel` 返回：头部信息、子目录行、直属占用、错误数、扫描时间、Top-N。

全程只读当前快照，不触发扫描。

### 4.4 子树刷新（浏览器里按 `r`）

1. tui 调用 `enqueue_scan(watch_id, Subtree{path})`。
2. service 发现当前快照不存在，或该路径不在当前快照里，就改为全量扫描。
3. scan 以该路径为根，走与全量扫描相同的遍历和聚合。
4. scan 线程调用 storage 的 `apply_subtree_refresh`：一个事务里替换子树的行，显式删除旧 `top_files` 后插入新候选，并沿祖先链重算合计。
5. service 通知 tui；tui 重新读取当前目录。

存储语义见 [ADR-0011](./decision/0011-subtree-refresh-storage.md)。

### 4.5 CLI 扫描

1. cli 调用 `scan_blocking(watch_id, scope, progress)`，在调用线程上同步执行 4.2 的第 2 步到第 7 步。
2. cli 汇总各监控目录的结果：有不完整或失败时退出码为 3；按 `--json` 与否输出 JSON 或文本。

## 5. 数据模型概览

只列主干，字段与不变量见 design/domain-model.md。

| 类型 | 模块 | 含义 | 要点 |
|---|---|---|---|
| `Watch` | domain | 监控清单里的一个条目 | 有稳定的 `WatchId`，带覆盖配置 |
| `ScanState` | domain | 七个存储状态 | 定义见 spec.md §1.2 |
| `EntryStat` | fs | 一个目录项的元数据 | `FsBackend` 产出，输入给 scan |
| `DirNode` | scan | 扫描期间一个目录的直属统计 | 用整数下标互相引用，父节点总在子节点之前 |
| `DirRecord` | domain | 聚合后一个目录的完整统计 | `own` 加 `totals`，含有界 `top_files`，对应 `dir_stats` 表一行 |
| `TopFile` | domain | 一个直属常规文件的 Top-N 记录 | `name`、`allocated_size`、`logical_size`，对应 `top_files` 表一行 |
| `ScanOutcome` | domain | 一次扫描的完整结果 | 含 `DirRecord` 列表、错误列表、计数、配置摘要、范围 |
| `ScanScope` | domain | 扫描范围 | `Full` 或带相对路径的 `Subtree` |
| `SnapshotMeta` | domain | 一份已提交快照的元数据 | 对应 `scans` 表一行 |
| `OverviewModel`、`DirViewModel`、`WatchDetails` | service | 给展示层的只读视图模型 | 由清单数据与快照拼装；`DirViewModel` 与 `WatchDetails` 携带当前目录 Top-N |

路径的表示约定全系统一致：`path` 是相对监控目录根的路径，始终用 `/` 分隔，根本身是空字符串。

## 6. 扫描工作流

```
validate root ──▶ traverse (bounded workers) ──▶ aggregate (bottom-up)
     │                    │                            │
     │                    ├─▶ progress events          │
     │                    └─▶ cancel check             │
     ▼                                                 ▼
  failed                                         build ScanOutcome
                                                       │
                                       ┌───────────────┴───────────────┐
                                       ▼                               ▼
                              commit_full_scan              apply_subtree_refresh
                              (single transaction)          (single transaction)
```

四个阶段依次执行，后一个阶段开始时前一个已经完全结束：

1. **验证根目录**：根目录必须存在、是目录、可读。失败即 `failed`，此时还没有碰任何数据。
2. **遍历**：`jobs` 个工作线程从共享的目录队列里取目录并处理，产出每个目录的直属统计与有界 Top-N 候选。
3. **聚合**：所有工作线程退出后，对节点数组做一次反向遍历，把子目录的合计累加到父目录；Top-N 候选按目录 path 字典序用独立 inode 集合去重，保证并行与串行结果一致。
4. **提交**：在单个事务里落库。取消或失败发生在任何一步，都不会走到这里。

取消在遍历阶段生效：每个目录开始前检查一次，处理目录项的过程中每隔若干条再检查一次。

## 7. 存储计量的落点

计量语义的规范在 spec.md 第 2 章，算法在 design/accounting.md。架构上要保证的是五条不变量：

- **恒等式**：对任何目录 d，`T(d) = own(d) + Σ T(c)`，c 取 d 的直接子目录。
- **去重范围**：硬链接只在一次扫描内去重；跨扫描、跨监控目录不去重，相关的合计带估算标记。
- **估算可见**：凡是推算出来的数字，进入视图模型时都带 `estimated` 标记，展示层不得自行判断。
- **口径唯一**：`allocated` 与 `logical` 两个口径从头到尾并列保存，展示时才选择显示哪一个。
- **Top-N 独立**：Top-N 去重不影响计量合计；每目录只保留有界候选，去重后允许少于 N。

## 8. 缓存策略

持久化的目录统计就是缓存，没有第二套缓存。

- **读路径**：按路径做索引查询，随机读取一个目录的直接子目录，不加载整棵树。
- **产生**：只在显式触发的扫描成功提交时产生。导航、排序、打开界面都不产生。
- **失效**：不自动失效。"陈旧"只是显示标记；数据损坏或无法迁移时才丢弃，并降级为"未扫描"。
- **界面侧**：子目录列表按需读取，缓存在界面状态里，直到该监控目录有新的提交。
- **一致性**：提交在一个事务内完成，读的一方要么看到旧快照，要么看到新快照。

## 9. 持久化概览

数据目录的布局与设计见 design/persistence.md，这里只列构成。

| 文件或表 | 内容 |
|---|---|
| `config.toml` | 应用配置，人工编辑 |
| `watchlist.toml` | 监控清单与每目录覆盖配置，程序维护，原子写入 |
| `dirscope.db` | SQLite 库 v2：`meta`、`scans`、`dir_stats`、`top_files`、`scan_errors`、`watch_state` 六张表 |
| `logs/` | 运行日志 |
| `locks/` | 每个监控目录一个扫描锁文件 |

快照的保留：每个监控目录按 `history.retain` 最多保留 5 份（默认，允许 2..=20）；`watch_state.current/previous` 仍只记录当前与上一份供主列表 delta 使用（[ADR-0021](./decision/0021-history-snapshots-and-trend.md)，细化 [ADR-0003](./decision/0003-history-snapshot-scope.md) 的 P1 部分）。

## 10. 并发模型

不使用异步运行时（[ADR-0006](./decision/0006-no-async-runtime.md)）。线程清单：

| 线程 | 数量 | 职责 |
|---|---|---|
| 主线程 | 1 | 界面事件循环与渲染；所有界面状态的修改都在这里 |
| 输入线程 | 1 | 读取终端事件并发往事件通道 |
| 调度线程 | 0 或 1 | 扫描队列非空时存在，逐个派发扫描任务 |
| 扫描工作线程 | 每个扫描 `jobs` 个 | 遍历与聚合；随扫描创建和结束 |

CLI 没有前三种线程，扫描在调用线程上同步执行。

通信规则：

- 单向通道。输入线程与扫描线程只发送事件，从不修改界面状态，所以界面状态不需要锁。
- 扫描内部的共享状态只有五样：目录队列（互斥锁保护的双端队列）、硬链接集合（互斥锁保护的哈希集合，只对多链接文件访问）、Top-N 独立 inode 集合（互斥锁保护的哈希集合，遍历结束后使用）、进度计数（原子整数）、取消标志（原子布尔）。
- 一个目录节点在创建之后，归处理它的那个工作线程独占，统计累加不需要锁。聚合阶段没有任何工作线程在运行，也不需要锁。
- 数据库读写各用一个连接，各由互斥锁保护。WAL 模式下读不被写阻塞，所以提交期间界面照常读取旧快照。
- 跨进程：数据库争用靠 `busy_timeout` 解决；每个监控目录一个文件锁，防止两个进程同时扫描同一个目录。

## 11. 错误处理策略

| 层 | 错误类型 | 典型情况 | 处理 |
|---|---|---|---|
| 配置 | `ConfigError` | 语法错误、类型不对、清单损坏 | 拒绝加载并报出行号；界面显示阻断错误屏，CLI 退出码 2 |
| 清单 | `WatchlistError` | 路径不存在、重复、找不到条目 | 拒绝操作；表单内联提示，CLI 退出码 2 |
| 扫描（致命） | `ScanFatalError` | 根目录不可访问、被取消、内部错误 | 中止扫描，不提交，保留旧快照 |
| 扫描（条目级） | `EntryErrorKind` | 权限不足、I/O 错误、资源耗尽 | 当作数据写进错误列表，结果为 `incomplete` |
| 持久化 | `StorageError` | 数据库损坏、schema 比程序新、磁盘满、被锁 | 中止提交；界面显示阻断错误屏，仅损坏时提供恢复入口，CLI 退出码 1 |
| 界面 | `TuiError` | 终端无法进入原始模式、尺寸过小 | 尺寸过小只做降级；其余情况恢复终端后报错退出 |
| 应用服务 | `ServiceError` | 以上各类的汇总，另有"已在扫描中" | 统一映射到退出码与提示文案 |

原则：

1. 条目级错误是数据，不是异常。
2. 致命错误不能让上一次的有效结果变成误导性数据。
3. 每个错误都归属于某一层，并带有用户可读的英文说明。
4. panic 只用于程序缺陷。界面层安装 panic hook，保证退出前恢复终端。

## 12. 平台差异

| 关注点 | macOS | Linux | 落点 |
|---|---|---|---|
| 元数据字段 | `MetadataExt` 提供 `blocks`、`nlink`、`ino`、`dev` | 同 | core::fs，两个平台共用 |
| 文件系统特有行为 | APFS 的克隆、压缩、本地快照；目录恒为 0 块；系统卷与数据卷的设备号相同（均已实测） | ext4、xfs、btrfs 的目录块与 reflink（待实测） | 写进已知限制与 spec.md 第 2 章 |
| 隐私保护 | TCC 对受保护目录返回 EPERM | 无 | 归入权限错误；已知受保护路径的授权提示在展示层派生（ADR-0019） |
| 配置与数据目录 | `~/Library/Application Support/dirscope/` | 遵循 XDG | core::config |
| 路径大小写 | 默认不敏感 | 默认敏感 | OQ-03 |
| 文件锁 | `File::try_lock`（RV-11 已实测：第二个进程取锁失败并报"已在扫描中"） | 同 | core::service |

## 13. 性能设计要点

- **内存**：只保存目录节点与每目录有界 Top-N 候选，目录项流式处理。节点大小的估算见 design/scanning.md。
- **CPU**：每个条目只做分类与整数累加。每个常规文件取一次元数据是系统调用的下限，省不掉。
- **I/O**：按目录批量读取目录项；不打开文件，只取元数据。
- **进度**：节流到每秒 20 次，界面把一批事件合并后只重绘一次。
- **界面**：列表虚拟化，只渲染可见的行。
- **数据库**：单事务批量插入；读写用不同的连接。
- **并发**：先串行，默认并发度由基准决定（OQ-01）。
- **原则**：只优化实测出来的瓶颈（Phase 5）。

## 14. 可扩展性

| 未来特性 | 现在留好的接入点 | 到时不用改的 |
|---|---|---|
| 历史趋势 | 已实现（ADR-0021）：`scans` 表按监控目录关联有界份数，保留策略集中在一个函数；详情弹层显示文本趋势 | 表结构、主列表 delta 口径 |
| 定时刷新 | 扫描协调器的入队接口 `enqueue_scan` | 扫描引擎、存储 |
| Top-N 大文件 | 已实现（ADR-0020）：每目录有界候选、`top_files` 表与服务查询 | 计量合计口径 |
| 跟随符号链接 | `ScanPolicy` 已有开关位；实现时在 fs 层加环检测 | 计量逻辑 |
| Windows | fs 模块新增一个平台实现 | 扫描引擎、计量、存储、界面 |

不为插件化做预留。

## 15. 设计决策索引

| 编号 | 决策 | 状态 |
|---|---|---|
| [ADR-0001](./decision/0001-tech-stack.md) | 技术栈：Rust + Ratatui | 已确认 |
| [ADR-0002](./decision/0002-target-platforms.md) | 目标平台：macOS 与 Linux | 已确认 |
| [ADR-0003](./decision/0003-history-snapshot-scope.md) | 快照保留：当前与上一份 | 已确认 |
| [ADR-0005](./decision/0005-crate-layout.md) | crate 结构：core、tui、cli 三个 | 已确认 |
| [ADR-0006](./decision/0006-no-async-runtime.md) | 并发：线程加通道，不用异步运行时 | 已确认 |
| [ADR-0007](./decision/0007-persistence-engine.md) | 持久化：SQLite 单文件库 | 已确认 |
| [ADR-0008](./decision/0008-scan-engine-structure.md) | 扫描引擎：两阶段聚合，单事务提交 | 已确认 |
| [ADR-0009](./decision/0009-filesystem-abstraction.md) | 文件系统抽象层 | 已确认 |
| [ADR-0010](./decision/0010-config-layout.md) | 配置：两个 TOML 文件 | 已确认 |
| [ADR-0011](./decision/0011-subtree-refresh-storage.md) | 子树刷新：原地替换，祖先重算 | 已确认 |
| [ADR-0020](./decision/0020-top-n-files.md) | Top-N 大文件：每目录有界候选，schema v2 | 已确认（2026-12-06） |
| [ADR-0021](./decision/0021-history-snapshots-and-trend.md) | 历史快照与趋势：有界保留与详情弹层文本趋势 | 已确认（2026-12-06） |

## 16. 详细设计索引

| 文档 | 内容 | 对应的逻辑组件 |
|---|---|---|
| [design/domain-model.md](./design/domain-model.md) | 类型定义、状态派生、不变量、错误类型 | 领域模型 |
| [design/scanning.md](./design/scanning.md) | 遍历算法、并发、取消、进度、排除规则、错误分类 | 扫描引擎、文件系统抽象层 |
| [design/accounting.md](./design/accounting.md) | 条目分类、聚合算法、硬链接去重、估算标记、总览合计 | 存储计量层 |
| [design/persistence.md](./design/persistence.md) | 表结构、事务、保留策略、迁移、损坏恢复 | 持久化层 |
| [design/config.md](./design/config.md) | 目录位置、两个配置文件的结构、加载流程、原子写入 | 配置层 |
| [design/service.md](./design/service.md) | 用例清单、接口、扫描协调器、视图模型 | 应用服务层 |
| [design/cli.md](./design/cli.md) | 命令定义、处理流程、JSON 结构、退出码 | CLI 层 |
| [design/tui.md](./design/tui.md) | 事件循环、状态、键位路由、视图布局、弹层 | TUI 层 |
| [design/testing.md](./design/testing.md) | 分层测试、测试替身、快照测试、性能基准 | 全部 |
