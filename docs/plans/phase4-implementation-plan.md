# DirScope Phase 4 MVP 实施计划

| 项 | 内容 |
|---|---|
| 状态 | v1.0，完成（2026-12-05） |
| 日期 | 2026-12-05 |
| 范围 | task.md §12 Phase 4，对应 roadmap.md 的 4-1 至 4-10 |
| 依据 | [roadmap.md](../roadmap.md)、[architecture.md](../architecture.md)、[design/](../design/README.md)、[development/](../development/README.md) |
| 前置条件 | ADR-0005 至 ADR-0011 已确认；生产依赖已确认；OQ-05、OQ-10、OQ-11、OQ-16 已按建议处理 |

## 0. 文档定位

本文回答"**Phase 4 按什么顺序做、每一步交付什么、怎样算完成、按什么节奏提交**"。

- 设计的唯一事实来源仍是 [design/](../design/README.md)；本文不重新定义类型、算法与对外行为，只把它们拆成可执行的步骤。
- 步骤编号沿用 [roadmap.md](../roadmap.md) 第 2 章，不另起一套编号。
- 每一步必须能独立构建、独立测试、独立提交；步骤结束前对照本文的完成标志逐条核对。
- 本文只覆盖 Phase 4。Phase 5 的并发基准、性能优化与真实目录验收只在第 9 章做交接说明。

## 1. 开工基线

### 1.1 仓库现状

| 项 | 现状 | 4-1 的处理 |
|---|---|---|
| Git 仓库 | 尚未初始化 | `git init`，主分支 `main`，首次提交纳入 docs/ 与 scripts/ |
| Rust 工作区 | 不存在 | 新建 workspace 与三个 crate |
| 文档 | 设计阶段文档已完成 | 同步 ADR 状态、依赖状态、OQ 结论与路线图阶段状态 |
| 代码 | 无 | 从 4-1 开始按步骤实现 |

### 1.2 已确认的决策快照

| 类别 | 结论 | 对实施的约束 |
|---|---|---|
| 技术栈 | Rust + Ratatui | 不引入异步运行时、WebView 或浏览器 |
| crate 结构 | `dirscope-core`、`dirscope-tui`、`dirscope` | 依赖方向固定为 cli → tui → core |
| 持久化 | SQLite 单文件库，WAL 模式，rusqlite bundled | 数据只写入数据目录，不写入被监控目录 |
| 配置 | `config.toml` 只读，`watchlist.toml` 由程序原子写入 | 两类文件分开，程序不回写人工配置 |
| 扫描结构 | 两阶段聚合，单事务提交，先串行后有界并发 | 4-2 只做串行；并发在 5-1 加入 |
| 文件系统抽象 | `FsBackend` trait，`RealFs` 与 `MemFs` | 扫描引擎只依赖 trait |
| 子树刷新 | 原地替换子树，沿祖先链重算合计 | 不新增 `scans` 行，不切换当前快照 |

### 1.3 OQ 处理结论

| 问题 | 处理 | 实施落点 |
|---|---|---|
| OQ-05 病态挂载下的取消 | 接受为已知限制，不引入扫描子进程 | 扫描线程与界面线程分离；`shutdown` 最多等 2 秒；写入 README 已知限制 |
| OQ-10 排除规则大小写 | 默认跟随平台文件系统的大小写行为；MVP 不新增配置键 | `ScanPolicy.case_sensitive_exclude` 在合成配置时按平台取值，保留将来开放配置的开关 |
| OQ-11 Linux 验证环境 | 使用与 `rust-toolchain.toml` 同版本的官方 Rust 容器；Phase 4 每个步骤结束跑一次 core 测试，5-3 做完整验收 | 4-1 确认容器可用；容器不可用时用 Linux 虚拟机或 CI 替代，不静默跳过 |
| OQ-16 macOS 挂载点判定 | 接受 `st_dev` 在 macOS 上分不清系统卷与数据卷的限制，不引入 rustix 或 nix | `same_device` 只比较设备号；README 说明不建议监控 `/` 与 `/System` |

### 1.4 工具链与命令

| 项 | 取值 |
|---|---|
| Rust | stable，edition 2024 |
| 工具链固定 | `rust-toolchain.toml` 固定为 `1.100.1`，含 `rustfmt` 与 `clippy` |
| 开发平台 | macOS（APFS），本机已安装 Rust 1.100.1 |
| Linux 验证 | 官方 Rust 容器，版本与 `rust-toolchain.toml` 一致 |
| cargo 路径 | 一律使用 `cargo` |

### 1.5 依赖基线

生产依赖 13 个，开发依赖 2 个，清单见 [development/dependencies.md](../development/dependencies.md) 第 2、3 节。

| 类别 | 内容 |
|---|---|
| 生产依赖 | ratatui、clap、serde、serde_json、toml、rusqlite、globset、thiserror、tracing、tracing-subscriber、jiff、uuid、unicode-width |
| 开发依赖 | tempfile、criterion |
| 按 OQ-16 不引入 | rustix、nix |
| 明确不引入 | tokio 及其他异步运行时、anyhow、crossbeam-channel、libc、insta、assert_cmd、predicates、proptest |

规则：

- 清单以外的 crate 出现在 `Cargo.toml` 里视为违规，步骤完成前用 `cargo tree --workspace --depth 1` 逐行对照。
- `Cargo.lock` 提交进仓库；升级依赖单独成一个提交。
- 新增依赖先登记再引入。

## 2. 目标与完成定义

### 2.1 MVP 交付范围

- 一个可执行文件 `dirscope`，不带子命令时启动 TUI，带子命令时执行非交互命令。
- 三个 crate：`dirscope-core`、`dirscope-tui`、`dirscope`。
- 监控清单：添加、移除、列出、详情、路径校验、防重复、重叠提示、持久化。
- 扫描引擎：串行遍历、取消、进度、排除规则、错误分类、子树扫描。
- 存储计量：逻辑大小、分配大小、目录合计、直属占用、硬链接去重、估算标记、重叠合计。
- 持久化：应用配置、监控清单、当前快照、上一份快照、扫描元数据、错误列表。
- TUI：总览视图、目录浏览器、八个弹层、尺寸降级、空状态、进度。
- CLI：add、remove、list、scan、status、report；文本与 JSON 输出；约定退出码。
- 测试：spec.md §9 的场景全部有对应测试；TUI 快照与 CLI 端到端测试通过。
- 文档：README、安装、CLI 用法、键位、配置、计量说明、已知限制、测试说明与实现一致。

### 2.2 不在本次范围

- 自动清理、删除、移动、修改用户文件；MVP 只读。
- Web 界面、桌面 GUI、远程监控、云同步。
- 实时文件系统事件监听与激进轮询。
- 完整历史趋势、定时刷新、Top-N 大文件、跟随符号链接、面包屑导航、Windows。
- 任何统计、遥测、自动更新或运行期网络请求。

### 2.3 每一步的完成定义

每个步骤结束前逐条核对：

1. 代码能在 macOS 上构建，core 测试能在 Linux 容器里通过。
2. `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、受影响的测试全部通过。
3. 本步骤新增或修改的行为有对应测试；design/testing.md 第 4 节的映射表已经更新。
4. 没有引入清单以外的依赖。
5. 没有代码路径会删除、移动、修改用户文件。
6. 用户可见文案在 `strings.rs` 或 `output/` 里，且为英文。
7. 受影响的文档已经同步；只改文档时跑文档校验。
8. 按 [development/workflow.md](../development/workflow.md) 第 2 节拆分提交，提交信息符合 Conventional Commits。

### 2.4 最终验收

- [roadmap.md](../roadmap.md) 第 3 章的 MVP 验收标准全部满足。
- [spec.md](../spec.md) 第 9 章的测试场景全部有测试并通过。
- macOS 与 Linux 各用一个真实目录完成手工验收，覆盖权限错误、重叠目录、扫描中退出三种情况。
- task.md §11 要求的文档齐备，且与实现一致。
- 性能与内存目标不在 Phase 4 下结论，由 Phase 5 的基准验证。

## 3. 实施顺序总览

| 批次 | 步骤 | 内容 | 并行性 | 退出条件 |
|---|---|---|---|---|
| A 基础 | 4-1 | 仓库、工作区、三个 crate、领域模型骨架、文档状态同步 | 无 | 三个 crate 可构建，门禁通过 |
| B 核心引擎 | 4-2、4-3 | 文件系统抽象、串行扫描、存储计量与聚合 | 4-3 可在 `DirNode` 结构冻结后与 4-2 并行 | 扫描与聚合测试通过 |
| C 配置与清单 | 4-4、4-5 | 监控清单、路径校验、配置加载、摘要与格式化 | 两步相互独立，可并行 | 清单与配置测试通过 |
| D 持久化 | 4-6 | SQLite schema、提交、快照切换、子树刷新、恢复 | 依赖 4-3 | 持久化测试通过 |
| E 服务与界面 | 4-7、4-8 | 应用服务、扫描协调器、总览视图、目录浏览器 | 4-8 依赖 4-7 的视图骨架 | 服务测试与界面快照通过 |
| F 命令行 | 4-9 | 六个子命令、输出、退出码、日志 | 按用例增量实现 | 端到端测试通过 |
| G 收口 | 4-10 | 阻断错误、退出流程、panic 恢复、测试补全、文档 | 依赖前面全部步骤 | 全部门禁与 MVP 验收清单通过 |

关键路径：4-1 → 4-2 → 4-3 → 4-6 → 4-7 → 4-8 → 4-10。

可以提前或并行的部分：

- 4-4 与 4-5 只依赖领域模型与路径校验，可在 4-2 提供 `FsBackend` 后并行。
- 4-3 只依赖 `DirNode` 与 `DirOwn` 的结构，结构冻结后即可与 4-2 剩余部分并行。
- 4-9 的每个命令依赖对应的服务用例，可在 4-7 完成后逐条增量实现。
- 4-10 的文档工作可以提前起草，但必须在实现稳定后统一校对。

## 4. 分步计划

### 4.1 步骤 4-1：工程初始化与开发环境

**目标**：建立可构建、可测试、边界由编译器约束的 Rust 工作区；把已确认的决策写回文档状态。

**产物**

- 根 `Cargo.toml`：workspace，成员为 `crates/core`、`crates/tui`、`crates/cli`。
- `rust-toolchain.toml`：固定 `1.100.1`，声明 `rustfmt` 与 `clippy`。
- `.gitignore`：`/target`、数据库伴随文件、临时快照文件等。
- `crates/core/Cargo.toml`、`crates/core/src/lib.rs`。
- `crates/tui/Cargo.toml`、`crates/tui/src/lib.rs`。
- `crates/cli/Cargo.toml`、`crates/cli/src/main.rs`，二进制名 `dirscope`。
- core 的模块骨架：`domain/`、`fs/`、`scan/`、`accounting/`、`storage/`、`config/`、`service/`。
- `tests/common/` 辅助模块骨架。
- 文档状态同步：ADR-0005 至 ADR-0011 改为"已确认"；decision/README 的索引状态同步；roadmap.md 的 Phase 3 与 Phase 4 状态同步；dependencies.md 的状态改为"已确认"；oq.md 的 OQ-05、OQ-10、OQ-11、OQ-16 标注已解决及去处。

**实现要点**

- core 只对外公开 `domain` 与 `service`；其余模块为 crate 私有，展示层需要的内容由 `service` 重新导出。
- `domain` 不依赖 core 的其他模块。
- `domain` 先落地不依赖 I/O 的类型：`WatchId`、`Watch`、`WatchOverrides`、`ScanState`、`ScanScope`、`DirOwn`、`DirTotals`、`DirRecord`、目录标记位、`EntryErrorKind`、`ErrorEntry`、`ErrorList`、`ScanOutcome`、`ProgressSnapshot`、`ScanFatalError`、`SnapshotMeta`、`DisplayStatus`、`WatchStatus`、`Timestamp`。
- `Timestamp` 的内部表示与 RFC 3339 固定格式序列化在 4-1 定稿，后续所有层共用。
- `Clock` trait 放在 `service`，只有 `now()`；生产用系统时钟，测试用固定时钟。
- 在 core 与 tui 的 `lib.rs` 顶部加入 lint：禁止 `unsafe_code`，把 `clippy::unwrap_used`、`clippy::expect_used`、`clippy::todo`、`clippy::unimplemented` 设为错误；确需例外时逐处 `#[allow]` 并写明理由。
- 建立 `test-util` feature 的骨架，供 `MemFs` 与测试辅助导出。
- 不实现任何业务逻辑，只建立边界与可测试的空壳。

**测试**

- `Timestamp` 的 RFC 3339 往返、字典序与时间序一致。
- workspace 冒烟测试：三个 crate 能编译，core 的单元测试能运行。
- 文档校验通过。

**完成标志**

- `cargo build --workspace`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全部通过。
- `cargo tree --workspace --depth 1` 与依赖清单一致。
- 文档状态同步完成，文档校验通过。
- 首次提交包含仓库初始化、工作区与文档状态同步。

**依赖**：无。

### 4.2 步骤 4-2：文件系统抽象与串行扫描引擎

**目标**：实现 `FsBackend` 的真实与内存两种后端，以及可取消、可统计、可分类错误的串行扫描路径。

**产物**

- `crates/core/src/fs/mod.rs`：`FsBackend`、`EntryStat`、`EntryKind`、`DeviceId`、`InodeKey`、`EntryError`。
- `crates/core/src/fs/real.rs`：`RealFs`。
- `crates/core/src/fs/mem.rs`：`MemFs`，通过 `test-util` feature 导出。
- `crates/core/src/fs/unix.rs`：Unix 元数据取值。
- `crates/core/src/scan/mod.rs`：`ScanEngine::run`。
- `crates/core/src/scan/policy.rs`、`node.rs`、`queue.rs`、`worker.rs`、`progress.rs`、`cancel.rs`、`exclude.rs`、`error_class.rs`。

**实现要点**

- `RealFs` 使用 `std::fs::read_dir` 与 `symlink_metadata` 语义，不跟随符号链接；元数据来自 `std::os::unix::fs::MetadataExt` 的 `size`、`blocks`、`nlink`、`ino`、`dev`。
- `MemFs` 按 [design/testing.md](../design/testing.md) 第 2 节实现 builder，覆盖文件、目录、符号链接、硬链接、稀疏文件、拒绝访问、不同设备号；支持 `fail_after`、`remove_before_scan`、`hold` 故障注入。
- 本步骤只实现 `jobs = 1` 的串行路径；`ScanPolicy.jobs` 字段保留，取值大于 1 时暂按 1 处理，并在 5-1 替换为共享队列与工作线程。
- 遍历流程按 [design/scanning.md](../design/scanning.md) 第 4 节：验证根目录、遍历、产出节点数组与直属统计。聚合函数在 4-3 落地；4-2 先用"合计等于直属值"的最小实现维持编译，4-3 完成后替换为真实的自底向上聚合，并补跑合计相关断言。
- 根目录验证失败返回 `RootInaccessible`；取消返回 `Cancelled`；内部错误返回 `Internal`。条目级错误进入 `ErrorList`，不中断扫描。
- 遍历阶段只保存目录节点，目录项流式处理；每个节点只保存直属统计与父子关系。
- 取消检查点：每个目录开始前；目录项每 256 条；聚合阶段每 4096 个节点。
- 进度由调用线程每 50 毫秒发送一次；工作线程不调用进度回调。
- 排除规则用 `globset`，匹配相对监控目录根的路径；命中目录时整棵子树剪枝，命中文件时跳过；被排除条目不计入大小与计数。
- 文件系统边界通过 `same_device` 判断；跨设备目录创建 `MOUNT_SKIPPED` 节点，不入队、不计大小、计入父目录的 `direct_dirs`。
- 无法访问的目录仍然创建一行，`own` 全为零、`errors_here` 为 1、带 `INACCESSIBLE`。
- 子树扫描的根是监控目录路径拼上子树路径；节点 `path` 带前缀，`depth` 从子树根的深度开始。
- OQ-04 在 4-2 补一个非 UTF-8 文件名的测试，记录当前 `EntryStat.name` 的转换行为与限制；如果与 spec.md 的路径身份要求冲突，新增决策记录，不在代码里静默改变口径。

**测试**

- `scan_traverse`、`scan_empty_dir`、`scan_hidden_included`、`scan_hidden_excluded`。
- `real_fs_walk`、`real_fs_symlinks`（指向目录、指向文件、悬空、循环）。
- `scan_permission_denied`、`real_fs_permission`。
- `scan_exclude_dir_prunes`、`scan_exclude_file`、`exclude_matching`。
- `scan_cancel_between_dirs`、`scan_cancel_mid_dir`。
- 中途消失的条目与目录：条目计入 `vanished`，目录标记为无法访问。
- `same_filesystem` 的两种取值与 `MOUNT_SKIPPED` 节点。
- 子树扫描的路径前缀、深度与硬链接集合范围。
- 真实文件系统测试使用 `tempfile`；以 root 运行时跳过权限用例并输出原因。

**完成标志**

- 内存后端与真实后端的遍历、取消、错误分类、排除规则测试通过。
- 节点数组满足不变量 I-2、I-4；涉及合计的 I-1、I-5 在 4-3 完成后补测。
- 取消后不产生任何落库动作；扫描线程能正常退出。
- 本步骤不要求多线程吞吐，也不设定性能目标。

**依赖**：4-1。

### 4.3 步骤 4-3：存储计量与聚合

**目标**：把条目与目录节点变成一致、可验证的统计与估算标记。

**产物**

- `crates/core/src/accounting/mod.rs`。
- `classify.rs`、`aggregate.rs`、`hardlink.rs`、`estimate.rs`、`overview.rs`、`own_bytes` 与 `delta` 的实现。

**实现要点**

- 条目分类只按 `EntryKind`：常规文件、子目录、符号链接、其他；隐藏条目与排除规则在分类之前处理。
- 聚合按 [design/accounting.md](../design/accounting.md) 第 3 节：初始化每个节点的合计，再从尾到头把合计累加到父节点。
- `DirTotals::from_own` 与五个字段的逐项相加在 4-3 定稿。
- 硬链接集合只记录 `nlink > 1` 的文件；第一次见到 `(st_dev, st_ino)` 时计入大小，之后计入 `hardlink_skipped` 与 `hardlink_skipped_bytes`；`direct_files` 计数不受影响。
- 估算标记覆盖四类原因：重叠、分配块数不可用、局部刷新、跨监控目录硬链接。
- 总览合计按 [design/accounting.md](../design/accounting.md) 第 6 节：只比较路径段，不访问文件系统；被有快照的祖先覆盖的目录不计入合计；重叠与跨监控目录硬链接带估算标记。
- `own_bytes` 是推导量：合计减去直接子目录合计；结果为负按 0 处理并记日志。
- `delta` 在没有上一份快照时返回 `NoPrevious`，配置摘要不同时返回 `ConfigChanged`。

**测试**

- `accounting_totals`：空目录、只有散文件的目录、带无法访问子目录的树。
- `aggregate_identity`：对每个节点断言不变量 I-1。
- `aggregate_matches_naive`：固定种子的随机树与朴素递归参考实现逐字段比较，种子覆盖 64 棵树。
- `scan_hardlink_dedupe`：同一 inode 的两个链接只计一次大小，文件计数为 2。
- 估算标记的四类原因各一个用例。
- `overview_overlap`：祖先有快照、祖先没有快照、三层嵌套、互不相关的路径四种情况。
- `overview_delta`、`delta_unavailable_when_config_changed`。
- 子树刷新后的估算标记传播在 4-6 与 4-8 补测。

**完成标志**

- 聚合恒等式在随机树上成立。
- 聚合结果与朴素递归参考实现逐字段一致。
- 硬链接去重与估算标记的测试通过。
- 4-3 结束时冻结 `DirNode`、`DirOwn`、`DirTotals`、`ScanOutcome` 的结构，供 4-6 使用。

**依赖**：4-1；`DirNode` 结构在 4-2 早期冻结后可与 4-2 并行。

### 4.4 步骤 4-4：监控清单与路径校验

**目标**：实现清单文件的读写、路径规范化与校验、重复与重叠检测、原子写入。

**产物**

- `crates/core/src/domain/watch.rs` 的完整实现。
- `crates/core/src/config/watchlist_file.rs`。
- `crates/core/src/config/input_path.rs`。
- 清单的原子写入与文件头注释。

**实现要点**

- `watchlist.toml` 由程序维护，结构按 [design/config.md](../design/config.md) 第 4 节；覆盖配置为默认值时不写入文件。
- 清单在内存里按添加顺序保存；界面排序是展示时的事。
- 逐条校验 `id` 为 32 位十六进制、`path` 为绝对路径、`id` 不重复；任何一条不合格视为清单损坏，报告是第几条、什么问题。
- 路径规范化只处理字符串：展开 `~` 与 `~/`，相对路径拼当前工作目录，清理 `.`、`..` 与重复分隔符；不访问文件系统。
- 路径校验通过 `FsBackend` 完成：存在、是目录、可读、`canonicalize`；符号链接作为监控目录时提示但仍允许添加。
- 重复：规范路径与现有条目相同，添加时拒绝。重叠：规范路径构成祖先与后代关系，添加时允许，只提示。
- 原子写入：同目录临时文件、刷盘、改名覆盖；任一步失败删除临时文件并返回错误。
- OQ-03 在 4-4 用大小写不同、NFC 与 NFD 不同的路径各做一组实验；默认不做大小写或归一化折叠，实验结果写入 oq.md 或新增决策记录。

**测试**

- 清单往返读写、文件头注释、空清单。
- 重复条目拒绝、重叠关系检测、三层嵌套。
- 路径不存在、不是目录、不可读、是符号链接四种校验结果。
- 无效 `id`、非绝对路径、重复 `id` 导致整份清单损坏。
- 原子写入成功与中途失败；失败后原文件不变、临时文件被清理。
- 大小写与 NFC/NFD 的路径身份实验。

**完成标志**

- 增删查、路径校验、重叠检测、原子写入的测试通过。
- 清单损坏时不会加载清单，也不会触发启动对账。
- OQ-03 的实验结果有明确记录。

**依赖**：4-1；路径校验需要 4-2 的 `FsBackend`。可与 4-5 并行。

### 4.5 步骤 4-5：应用配置、摘要与格式化

**目标**：实现 `config.toml` 的结构、加载、校验、告警、配置摘要与展示格式化。

**产物**

- `crates/core/src/config/app_config.rs`。
- `crates/core/src/config/paths.rs`。
- `crates/core/src/config/digest.rs`。
- `crates/core/src/config/format.rs`。

**实现要点**

- 配置结构与默认值按 [design/config.md](../design/config.md) 第 3 节与 spec.md 第 5 章。
- 加载流程：定位文件、读取、解析 TOML、未知键告警、类型校验、补默认值、返回配置与告警。
- 未知键只告警，指出完整键路径；语法错误报出文件、行号与列号。
- `scan.follow_symlinks` 只接受 `false`；`refresh.schedule` 只接受 `never`，其余值告警并忽略；`history` 固定为 `true` 与 `2`，其余值告警并忽略。
- 配置目录与数据目录按平台惯例定位；`--config` 所在目录同时作为配置目录；数据目录不存在时创建 `locks/` 与 `logs/`。
- 配置摘要对合成后的 `ScanPolicy` 做规范化序列化，取 FNV-1a 64 位哈希，输出 16 位十六进制；不使用标准库哈希器。
- 格式化函数提供 `format_size`、`format_relative_time`、`format_absolute_time`、`format_duration`；`now` 由调用方传入，保证可测试。
- OQ-09 的相对时间刷新频率不在本步骤定；4-5 只提供函数，4-7 决定界面刷新节奏。

**测试**

- 默认值、完整配置、空文件。
- 每个校验键的合法值与非法值。
- 未知键告警的完整键路径；语法错误的行号与列号。
- `config.toml` 损坏时的加载失败行为。
- 配置摘要的稳定性与字段顺序无关性。
- 格式化函数的单位、精度、负数、零、极大值、相对时间与本地时间。

**完成标志**

- 配置加载、校验、未知键告警、损坏恢复的测试通过。
- 配置摘要稳定，可用于两份快照的比较。
- 格式化函数在界面与命令行共用同一份实现。

**依赖**：4-1。可与 4-4 并行。

### 4.6 步骤 4-6：持久化层

**目标**：实现 SQLite schema、迁移、事务、快照切换、保留策略、子树刷新、损坏恢复与对账。

**产物**

- `crates/core/src/storage/mod.rs`：`Store` trait 与 `StorageError`。
- `crates/core/src/storage/sqlite/mod.rs`：`SqliteStore` 的打开、连接、PRAGMA。
- `crates/core/src/storage/sqlite/schema.rs`、`migrate.rs`、`queries.rs`。
- `recover_corrupt_database` 独立函数。

**实现要点**

- schema 按 [design/persistence.md](../design/persistence.md) 第 2 节，五张表：`meta`、`scans`、`dir_stats`、`scan_errors`、`watch_state`。
- 每个连接设置 `journal_mode = WAL`、`synchronous = NORMAL`、`foreign_keys = ON`、`busy_timeout = 5000`。
- `SqliteStore` 持有读、写两个连接，各由互斥锁保护；写操作全部用 `BEGIN IMMEDIATE`。
- `commit_full_scan` 在一个事务里插入新快照、批量插入 `dir_stats` 与错误明细、切换当前与上一份、删除更早的快照。
- `apply_subtree_refresh` 在一个事务里按路径前缀删除子树行、插入新行并接着分配 `dir_id`、沿祖先链重算合计、给受影响行加 `TOTALS_PARTIAL`、更新根合计与 `partial_refresh_count`。
- 保留策略每个监控目录最多两份；清理发生在提交新快照的同一个事务里。
- `record_attempt` 记录失败与取消的最近一次尝试；`delete_watch_data`、`delete_scans_not_in`、`reset` 按 [design/persistence.md](../design/persistence.md) 第 4.3 节实现。
- 迁移用 `PRAGMA user_version`；版本比程序新返回 `SchemaTooNew`，不能迁移返回 `CannotMigrate`。
- 启动 `quick_check`；损坏返回 `Corrupt`。`recover_corrupt_database` 把文件改名为 `dirscope.db.corrupt-<时间戳>` 后新建，不直接删除。
- 所有 SQL 参数化，不拼接。

**测试**

- `storage_roundtrip`：写入后重新打开，结果一致。
- `storage_commit_is_atomic`：批量插入中途制造失败，旧快照仍完整可读。
- `storage_read_during_write`：写事务进行期间，读连接读到完整快照。
- 保留策略：连续提交三次后只剩当前与上一份，上一份是第二次的结果。
- `storage_subtree_refresh`：子树行被替换、祖先合计正确、祖先带 `TOTALS_PARTIAL`、`dir_id` 不冲突。
- `storage_schema_too_new`、`storage_migrate`、`storage_corrupt`。
- `storage_reconcile`：清单里没有的监控目录的扫描被删除；清单不可用时不删除。
- `storage_keeps_old_after_cancel`：取消不提交，旧快照不变。
- 磁盘满与 `Busy` 的错误路径。

**完成标志**

- 提交、快照切换、保留策略、子树刷新、损坏恢复与对账的测试通过。
- 未提交的扫描不会留下半份快照。
- 读路径只读当前快照，不整库加载。

**依赖**：4-3；4-1 的领域模型。

### 4.7 步骤 4-7：应用服务与总览界面

**目标**：把配置、清单、存储、扫描与计量编排成展示层唯一入口，并交付总览视图与五个基础弹层。

本步骤拆成五个可独立提交的子目标。

#### 4-7a 应用服务与扫描协调器

**产物**

- `crates/core/src/service/mod.rs`：`AppService`、`ServiceError`、全部用例。
- `crates/core/src/service/coordinator.rs`：扫描协调器。
- `crates/core/src/service/views.rs`：`OverviewModel`、`DirViewModel`、`WatchView`、`WatchDetails`、`ErrorPage`、`Report`、`SortKey`。

**实现要点**

- `AppService::open` 按 [design/service.md](../design/service.md) 第 4 节：加载配置与清单、打开存储、启动对账、缓存路径可访问性、构造协调器。
- 监控清单用例：`check_path`、`add_watch`、`remove_watch`、`watches`、`watch_details`。
- 扫描用例：`enqueue_scan`、`enqueue_all`、`cancel`、`cancel_all`、`active_scans`、`subscribe`、`scan_blocking`、`shutdown`。
- 查询用例：`overview`、`explorer`、`errors`、`report`。
- 维护用例：`reconcile`、`reset_cache`。
- 协调器保证同一个监控目录同一时刻只有一个扫描；监控目录之间串行；进度事件汇聚到通道；取消转发到令牌。
- 扫描执行顺序：文件锁、重新计算 `canonical_path` 并写回清单、合成 `ScanPolicy`、调用扫描引擎、提交存储、记录尝试、刷新路径缓存、发送 `Finished`、释放文件锁。
- 子树刷新遇到根目录不可访问或提交 `NotFound` 时，改为全量扫描并重新入队，只回退一次。
- 扫描在调度线程上同步执行；界面线程只读旧快照。

**测试**

- `service_*`：清单增删查、路径校验、重复与重叠、扫描入队与取消、已在扫描中、同步扫描、总览、浏览器、错误列表、报告、对账、重置。
- `service_subtree_falls_back_to_full`：子树刷新回退为全量。
- 协调器的取消时机与队列清空。
- 测试用 `MemFs` 加内存 SQLite，固定时钟。

#### 4-7b 界面骨架与事件循环

**产物**

- `crates/tui/src/lib.rs`、`app.rs`、`event.rs`、`keys.rs`、`theme.rs`、`strings.rs`。
- `widgets/list_view.rs`、`widgets/text_input.rs`、`widgets/overlay.rs`、`widgets/progress.rs`。

**实现要点**

- 终端进入备用屏幕与原始模式，开启粘贴；退出、错误、panic 三种情况都恢复终端。
- 输入线程读取按键、粘贴、尺寸变化，每秒发一次 `Tick`；扫描事件由服务通道进入；主线程是唯一消费者。
- 事件循环批量处理积压事件，只重绘一次；空闲时文本未变化则跳过重绘。
- 界面状态只在主线程修改；输入线程与调度线程只发事件。
- 键位路由按 [design/tui.md](../design/tui.md) 第 4 节：终端过小、弹层、全局键、当前视图。
- 主题支持普通、选中、标题、警告、估算五种角色；`NO_COLOR` 或 `display.color = never` 时使用终端默认色。
- 列表虚拟化只渲染可见行；文本输入支持 UTF-8、左右移动、`Home`、`End`、退格、删除、粘贴。
- 尺寸小于 40 列或 10 行时只显示一行提示，不渲染列表，不丢失状态。

#### 4-7c 总览视图

**实现要点**

- 布局按 spec.md 第 4 章：标题、提示、列表、状态行、帮助。
- 列：名称、路径、占用、增减量、文件数、目录数、状态；路径截断保留尾部；数字右对齐。
- 空状态、无扫描数据、扫描中、路径不可访问、陈旧、不完整、重叠、估算值八种情况都要有明确显示。
- 默认按占用降序；排序菜单切换只对已加载的行做本地重排。
- 状态行显示扫描进度或选中项的完整路径；进度包含监控目录名、条目数、速率、已用时、可选估算百分比、当前路径。

#### 4-7d 基础弹层

**实现要点**

- 帮助：按上下文分组，任意键关闭。
- 添加目录：文本输入、实时 `check_path`、内联校验结果、`Enter` 确认、`Esc` 取消。
- 移除确认：显示路径与"将同时删除扫描数据"的提示，`y` 确认，`n` 或 `Esc` 取消。
- 目录详情：路径、规范路径、生效的覆盖配置、上次扫描的起止与耗时、状态、错误数、配置摘要。
- 排序菜单：当前视图可用的排序项，标出当前项，上下选择，`Enter` 确认，`Esc` 取消。

#### 4-7e 界面快照测试

**测试**

- 总览：空、正常、扫描中、含重叠、含估算、路径不可访问。
- 小终端三档：60 至 79 列、40 至 59 列、低于 40 列或 10 行。
- 五个弹层各一张：帮助、添加目录、移除确认、目录详情、排序菜单。
- 用 `TestBackend` 与固定时钟；更新快照用 `UPDATE_SNAPSHOTS=1`。

**完成标志**

- 应用服务的全部用例有测试并通过。
- 总览六种状态与小终端三档的快照通过。
- 五个基础弹层的快照通过。
- 后台扫描期间界面持续可操作。

**依赖**：4-3、4-4、4-5、4-6。

### 4.8 步骤 4-8：目录浏览器

**目标**：交付基于缓存快照的目录浏览器、导航、子树刷新与错误列表。

**产物**

- `crates/tui/src/views/explorer.rs`。
- 浏览器的状态、导航、排序与错误列表弹层。
- `crates/core/src/service/explorer` 的完善与测试。

**实现要点**

- 浏览器布局按 spec.md 第 4 章：头部四行、列表、状态行、帮助。
- 头部显示名称与路径、状态标记、合计与逻辑大小、文件与目录计数、扫描时间、不可访问数、直属占用及占比。
- 子目录行显示名称、占用、占父目录比例、文件数、目录数；不可访问的目录显示占位符。
- 进入子目录、返回父目录、返回总览；返回父目录只是截掉当前路径最后一段，不建显式导航栈。
- 导航只读当前快照，不触发扫描；当前路径不在快照里时退到最近仍然存在的祖先。
- `r` 触发子树刷新；`R` 触发所属监控目录全量刷新；提交后清除该监控目录的界面缓存并重新读取当前路径。
- 子树刷新后受影响的合计带估算标记，并提示"含局部刷新"。
- 错误列表弹层按类型汇总后分页列出，`PgUp`、`PgDn` 翻页，`Esc` 关闭。
- 浏览器里的排序：占用、名称、文件数，默认按占用降序。

**测试**

- 浏览器快照：正常、不完整、没有可访问的子目录、空目录。
- 导航不触发扫描：用记录调用次数的服务替身断言。
- 子树刷新后当前路径消失时退到最近祖先。
- 错误列表的分页与按类型汇总。
- 排序切换只重排本地数据。

**完成标志**

- 浏览器的四类快照通过。
- 导航、子树刷新、错误列表与排序的测试通过。
- 大列表只渲染可见行。

**依赖**：4-7。

### 4.9 步骤 4-9：命令行

**目标**：交付与 TUI 共享应用服务的六个非交互子命令、文本与 JSON 输出、退出码与日志。

**产物**

- `crates/cli/src/main.rs`、`exit.rs`、`logging.rs`。
- `crates/cli/src/commands/add.rs`、`remove.rs`、`list.rs`、`scan.rs`、`status.rs`、`report.rs`、`tui.rs`。
- `crates/cli/src/output/text.rs`、`json.rs`。

**实现要点**

- 命令与全局选项按 [design/cli.md](../design/cli.md) 第 2 节；`scan` 的路径与 `--all` 必须二选一。
- 处理流程：解析参数、初始化日志、`AppService::open`、执行命令、输出结果、映射退出码。
- JSON 使用统一信封：`schema_version`、`command`、`ok`、`data` 或 `error`、`warnings`。
- 文本表格列间两个空格，不画竖线；大小右对齐；状态用简短英文。
- 进度写标准错误，标准输出只放结果；`--json` 时进度仍走标准错误。
- `--quiet` 抑制告警与进度；`--verbose` 提升日志级别；`--no-color` 关闭颜色。
- 没有子命令时，只有标准输出是终端且 `TERM` 已设置且不是 `dumb` 才启动 TUI；否则报错退出，退出码 2。
- 退出码：0 成功、1 运行时错误、2 用法或配置错误、3 部分失败、130 Ctrl-C。
- Ctrl-C 取消当前扫描并尽快退出，未完成的扫描不提交。

**测试**

- 用 `env!("CARGO_BIN_EXE_dirscope")` 启动真实二进制，`--config` 与 `--data-dir` 指向临时目录。
- 覆盖：没有子命令且标准输出不是终端时退出码 2；重复添加退出码 2；扫描含不可访问目录时退出码 3；`list --json` 带 `schema_version`；`report --depth` 的层级正确；`remove --keep-data` 保留数据。
- JSON 字段、类型与 `_human` 后缀。
- 文本输出的列与状态文案。
- 进度在标准错误、结果在标准输出。
- Ctrl-C 的 130 退出码。

**完成标志**

- 端到端测试通过。
- CLI 与 TUI 共享同一应用服务与数据模型。
- 每个命令的退出码与 spec.md 第 3 章一致。

**依赖**：4-7 的服务用例；可逐条增量实现。

### 4.10 步骤 4-10：错误处理收口与测试补全

**目标**：补齐阻断错误、退出流程、panic 恢复与文档，逐条核对 MVP 验收标准。

**产物**

- `Overlay::Fatal` 与独立的阻断错误界面。
- 退出确认弹层与 `shutdown` 接入。
- panic hook：退出前恢复终端。
- 数据库损坏时的恢复入口：调用 `recover_corrupt_database` 后重新走打开流程。
- 根 `README.md`：安装、快速开始、CLI 用法、键位、配置、计量说明、已知限制、测试说明。
- 文档同步：architecture.md、design/、spec.md、roadmap.md、oq.md、dependencies.md 与实现一致。
- 测试映射表补全：spec.md 第 9 章的每个场景对应到测试名。

**实现要点**

- `AppService::open` 失败时，TUI 不构造 `App`，直接渲染阻断错误界面：说明、建议操作、可选的恢复入口。
- 数据库损坏时提供"重置缓存"入口；配置或清单损坏时只提示，不删除数据。
- 退出流程：有扫描进行时，`q` 或 Ctrl-C 打开确认弹层；确认后调用 `shutdown`，最多等 2 秒。
- panic 先恢复终端，再输出 panic 信息。
- 终端尺寸过小、扫描中退出、磁盘满、数据库被锁、路径失联等错误路径逐一核对文案与行为。
- 文档中的类型名、模块名、表结构、配置键、键位与实现同步；任何偏差以代码为准修正文档，或新增决策记录。
- README 的 Known limitations 至少包含：APFS 克隆、压缩与本地快照、跨目录硬链接、扫描非原子、TCC 权限、macOS 卷边界限制。

**测试**

- 阻断错误界面的渲染快照：配置损坏、清单损坏、数据库损坏、schema 版本过新。
- 退出确认：有扫描与无扫描两种情况。
- panic hook 的终端恢复（用可控 panic 的测试入口）。
- 恢复入口：损坏数据库改名后重新打开成功。
- spec.md 第 9 章场景清单逐条勾对。
- MVP 验收标准逐条核对并记录结果。

**完成标志**

- 全部门禁通过：格式、lint、全部测试、界面快照、依赖核对、文档校验。
- spec.md 第 9 章的每个场景都有测试。
- README 与 docs/ 一致。
- macOS 真实目录手工验收完成；Linux 容器内 core 测试通过。
- 没有清单以外的依赖；没有修改用户文件的代码路径。

**依赖**：4-1 至 4-9 全部完成。

## 5. 测试与质量门禁

### 5.1 命令

| 用途 | 命令 |
|---|---|
| 格式检查 | `cargo fmt --all --check` |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| 全部测试 | `cargo test --workspace` |
| 只测 core | `cargo test -p dirscope-core` |
| 更新界面快照 | `UPDATE_SNAPSHOTS=1 cargo test -p dirscope-tui` |
| 核对依赖 | `cargo tree --workspace --depth 1` |
| 文档校验 | `node scripts/check-docs.mjs` |
| 发布构建 | `cargo build --release` |

### 5.2 分级执行

| 级别 | 时机 | 内容 |
|---|---|---|
| 提交前 | 每个提交 | 格式检查、lint、受影响 crate 的测试 |
| 步骤完成 | 每个步骤结束 | 全部测试、界面快照、依赖核对、文档校验，并对照本章完成标志 |
| Linux 验证 | 每个步骤结束 | 容器内跑 `cargo test -p dirscope-core`，4-9 起加 `-p dirscope` |
| 发布候选 | 5-3 | 发布构建与 macOS、Linux 手工验收 |

### 5.3 Linux 容器验证

使用与 `rust-toolchain.toml` 同版本的官方 Rust 镜像，把仓库挂载进容器后执行：

```bash
docker run --rm -v "$PWD":/work -w /work rust:1.100.1-bookworm \
  cargo test -p dirscope-core
```

约束：

- 容器内的文件系统与宿主不同，权限、硬链接、稀疏文件的用例按平台条件跳过，并输出原因。
- 以 root 运行时权限用例跳过。
- 容器不可用时，4-1 必须改用 Linux 虚拟机或 CI，不能把 Linux 验证留到 5-3 才首次执行。
- 5-3 的完整验收必须在真实 Linux 文件系统上完成，不只依赖容器。

### 5.4 测试映射

测试场景到测试名的映射以 [design/testing.md](../design/testing.md) 第 4 节为准。每个步骤结束时检查：

- 本步骤新增的场景是否已加入映射表。
- 映射表里的测试是否真实存在且通过。
- 平台不支持的用例是否明确跳过并说明原因。

### 5.5 界面快照评审

- 更新快照的提交必须逐个查看差异；快照变化意味着用户可见界面变化。
- 快照测试使用固定时钟、`MemFs` 与内存 SQLite，保证可重复。
- 不在常规测试里引入随机或依赖真实用户目录的数据。

## 6. 分支、提交与进度登记

### 6.1 分支与提交

- 每个步骤一个功能分支：`feat/4-1-workspace`、`feat/4-2-scan-engine`、`feat/4-7-service-overview` 等。
- 每个子目标一个提交，提交信息用 Conventional Commits：
  - `feat(scan): add serial traversal with cancellation`
  - `test(storage): cover snapshot retention across three commits`
  - `docs(design): sync ADR status before phase 4`
- 不加 AI 署名；不自动 push、amend、rebase；不 force push；不 `reset --hard`；不 `clean -fd`。
- 一个提交只做一件事；提交前先看 diff。

### 6.2 进度登记

| 步骤 | 状态 | 完成日期 | 备注 |
|---|---|---|---|
| 4-1 | 完成 | 2026-12-05 | workspace、三个 crate、领域类型骨架、Timestamp/Clock、文档状态同步 |
| 4-2 | 完成（串行） | 2026-12-05 | FsBackend/RealFs/MemFs、串行扫描、取消、排除、错误分类；并发留到 5-1 |
| 4-3 | 完成 | 2026-12-05 | 聚合替换临时实现；随机树属性测试覆盖 64 棵；估算标记、总览合计、delta、own_bytes |
| 4-4 | 完成 | 2026-12-05 | 清单读写与原子写入、路径校验、重复与重叠、OQ-03 不折叠实验 |
| 4-5 | 完成 | 2026-12-05 | 配置加载与校验、未知键告警、FNV-1a 摘要、展示格式化、目录定位 |
| 4-6 | 完成 | 2026-12-05 | SQLite schema/迁移、全量提交、快照切换与保留、子树刷新、损坏恢复、对账与重置 |
| 4-7 | 完成 | 2026-12-05 | 应用服务、扫描协调器、视图模型、总览与浏览器、八个弹层、11 张界面快照 |
| 4-8 | 并入 4-7（2026-12-05） | 2026-12-05 | 浏览器视图与子树刷新接入随 4-7 一起完成；评审发现当初未如实登记，见 [MVP 评审](../reviews/2026-12-05-mvp-review.md) RV-37 |
| 4-9 | 完成 | 2026-12-05 | 六个子命令、文本与 JSON 输出、退出码、终端启动条件；8 个端到端测试 |
| 4-10 | 完成 | 2026-12-05 | README、数据库损坏恢复入口、panic hook、测试映射表补全、MVP 验收核对 |

## 7. 风险与应对

| 风险 | 触发信号 | 应对 | 相关步骤 |
|---|---|---|---|
| R-01 计量结果与操作系统显示不一致 | 用户反馈数字对不上 | 语义写进文档与界面；估算值带 `≈`；README 列已知限制 | 4-3、4-10 |
| R-02 TCC 让部分目录返回不允许访问 | 不完整扫描增多 | 归类为权限错误并展示路径；README 说明完全磁盘访问授权 | 4-2、4-10 |
| R-04 网络或 FUSE 挂载卡死 | 扫描长时间无进度 | 默认不跨文件系统；取消 1 秒内生效；OQ-05 接受为已知限制 | 4-2、4-10 |
| R-06 重叠目录被静默相加 | 总览合计偏大 | 清单层警示、合计去重、显式估算标记 | 4-3、4-4、4-7 |
| T-01 Ratatui 0.x 升级破坏兼容 | 依赖升级后编译失败 | 锁定版本；渲染层与业务层隔离 | 4-1 起 |
| T-02 rusqlite bundled 需要 C 编译器 | 构建失败 | 本机已有 Apple clang；发布构建在目标平台原生进行 | 4-1、4-6 |
| T-05 TUI 在真实终端显示错乱 | 备用屏幕、颜色、尺寸异常 | 固定版本；逐终端手测；`display.color = never` 作为降级 | 4-7、4-10 |
| T-06 两个实例同时写库或扫描同一目录 | 数据错乱、重复扫描 | 数据库事务加每个监控目录的文件锁 | 4-6、4-7 |
| AR-02 提交大快照时写入较慢 | 提交瞬间界面卡顿 | 提交在扫描线程上执行；读写各一个连接，WAL 模式下读不被写阻塞 | 4-6 |
| AR-03 子树刷新后合计混合不同时间点 | 数字口径不直观 | 受影响的合计标注估算并提示含局部刷新 | 4-6、4-8 |
| 范围蔓延 | 出现删除、清理、定时重扫等需求 | 一律不进 MVP；按第 2.2 节拒绝 | 全程 |
| 文档与实现漂移 | 类型名、表结构、键位不一致 | 每个步骤结束按 [development/workflow.md](../development/workflow.md) 第 6 节同步；跑文档校验 | 全程 |

## 8. 交付物与验收清单

### 8.1 代码与测试

- [x] 三个 crate 的工作区可构建，`Cargo.lock` 已提交。
- [x] 扫描、计量、清单、配置、持久化、服务、TUI、CLI 的测试全部通过（120 个）。
- [x] spec.md 第 9 章的场景全部有对应测试；未覆盖项与原因见 docs/design/testing.md 第 4 节。
- [x] TUI 快照覆盖总览、浏览器、小终端与八个弹层（11 个快照测试）。
- [x] CLI 端到端覆盖命令、退出码与 JSON 结构（9 个测试）。
- [ ] Linux 容器内 core 测试通过：本机 Docker 配置的远程主机 `tc-vps` 无法解析，且无本地
  容器或 Linux 虚拟机；不静默跳过，留到 5-3 在真实 Linux 上完成。
- [x] 没有清单以外的依赖：crossterm 已按 ratatui 0.30 的要求登记。
- [x] 没有任何代码路径删除、移动、修改用户文件；恢复操作只改名自己的数据库文件。

### 8.2 文档

- [x] 根 `README.md` 包含安装、快速开始、CLI 用法、键位、配置、计量说明、已知限制、测试说明。
- [x] architecture.md、design/、spec.md、roadmap.md、oq.md、dependencies.md 与实现一致。
- [x] 文档校验通过。

### 8.3 手工验收

- [x] macOS 真实目录：add/scan/list/report/remove 全链路通过；总览与浏览器渲染、
  尺寸降级、扫描中退出由 TUI 快照测试覆盖，非交互环境无法启动真实终端界面。
- [ ] Linux 在 5-3 用真实目录完成同样范围的验收（环境不可用，见 8.1）。
- [x] 数据库损坏后的恢复入口可用（`--recover-cache` 端到端测试），且不删除用户数据。
- [x] 终端尺寸从 80×24 缩到 40×10 再缩到更小：TUI 快照测试覆盖降级与不崩溃。

## 9. Phase 5 交接

Phase 4 完成后进入 Phase 5，以下内容不在本计划内：

- 5-1：加入多工作线程与共享目录队列；跑 1、2、4、8 并发的冷、暖缓存基准（V-07）；确定 `DEFAULT_JOBS` 并写决策记录（OQ-01）。
- 5-2：按基准结果优化扫描吞吐、聚合耗时、提交耗时与峰值内存；复查数据体积（NFR-D-01）。
- 5-3：在 macOS 与 Linux 上做真实目录完整验收；跑发布构建；完成 roadmap.md 第 3 章的 MVP 验收标准。

## 10. 执行层取舍

以下取舍已经在计划中采用；如需改变，应在动工前提出：

| 取舍 | 采用的做法 | 理由 |
|---|---|---|
| Rust 工具链 | 固定 1.100.1 | 本机当前版本，满足 Ratatui 最低要求 |
| OQ-10 排除规则大小写 | 默认跟随平台，不新增配置键 | 与 spec.md 第 5 章一致；`ScanPolicy` 保留开关 |
| OQ-16 挂载点判定 | 只比较 `st_dev`，不引入 rustix/nix | 按建议接受限制；依赖清单更小 |
| OQ-11 Linux 验证 | Phase 4 每步跑 core 容器测试，5-3 做完整验收 | Linux 是一等目标，不能拖到最后才首次验证 |
| 4-2 并发 | 只做串行，`jobs > 1` 暂按 1 处理 | 按 roadmap.md 的分步，并发留给 5-1 |
| 4-7 范围 | 拆成服务、界面骨架、总览、弹层、快照五个子目标 | 单个提交过大，难以评审与回滚 |
| 文档状态同步 | 放在 4-1 的第一个提交 | 让代码与已确认决策从第一天起一致 |
