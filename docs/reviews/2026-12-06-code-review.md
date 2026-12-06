# DirScope 代码评审报告（Rust 工程视角）

| 项 | 内容 |
|---|---|
| 状态 | 完成，待业主确认处理范围 |
| 日期 | 2026-12-06 |
| 评审对象 | `dev` HEAD `80c1c94`（v0.2.2 注释标签之后的 5 笔本地提交；工作区干净，未推送） |
| 方法 | 四模块并行源码阅读 + 关键项交叉核验 + 临时探针（已撤销） + 全量门禁 |
| 关联文档 | [MVP 评审](./2026-12-05-mvp-review.md)、[整改记录](./2026-12-05-remediation.md)、[技术债务](../debt.md)、[架构](../architecture.md) |

## 0. 文档定位

本文回答"**整改收口后的当前代码，还有哪些工程缺陷与技术债，证据与改法是什么**"。

- 2026-12-05 的评审回答的是"实现与规格有哪些偏差、MVP 能否验收"；那 39 条评审项已全部关闭。本文不复述旧结论，只对当前提交重新取证；仅在发现回归时引用旧编号。
- 评审项统一编号 `CR-xx`，与旧编号 `RV-xx` 分开，避免把新发现误记为旧项的续篇。
- 证据标注：**实测** 指运行门禁或真实二进制；**探针** 指临时加入测试、取证后已删除；**阅读** 指从源码与依赖源码得出、未单独运行验证。
- 评审只记录发现与修复方向；要不要改、先改哪个由业主按 [决策索引](../decision/README.md) 决定，本文不改规格口径。

## 1. Executive Summary

**总体判断：底层引擎仍可靠，但整改收尾留下一个已复现的界面回归，另有扫描、并发、数据一致性与命令行契约方面的成组高危；全量门禁全绿并不能覆盖这些路径。**

- 一个确定的 CRITICAL：虚拟化列表先把数据切成可见窗口，却把**全局** `selected/offset` 交给 ratatui。按 `End` 后 60 行只渲染 1 行，属于 RV-08 修复后的真实回归，且现有测试恰好只测 offset=0。
- 高危集中在四类：串行与并行语义分叉（挂载点）、worker panic 的计数泄漏、协调器生命周期竞态（shutdown/reset/late-cancel）、以及 CLI 的 JSON 与 SIGINT 契约。它们都不是编译期可发现的问题，而是"状态机边界没有覆盖"的问题。
- `cargo fmt`、`cargo clippy`、`cargo test`（268 passed）、`check-docs` 全部通过。测试数量增长与路径覆盖并不同步：滚动后的渲染、`--jobs` 越界、错误超过 1000 条、watchlist 落盘失败这几条路径均无断言。
- 共 33 条：CRITICAL 1、HIGH 10、MEDIUM 15、LOW 7。没有发现会直接删除用户文件的缺陷；最高优先级是界面可用性回归，随后是并发与数据一致性。

## 2. Health Scores

| 类别 | 分数 | 依据 |
|---|---|---|
| Correctness Risk | 6/10 | 扫描计量与聚合主体可靠，但存在已复现的列表渲染回归和串行/并行分叉 |
| Type Safety | 7/10 | 两层 crate 禁用 `unsafe/unwrap`，领域类型清晰；索引、线程数、子树路径仍是未校验原语 |
| Observability | 6/10 | 错误分类与日志已成体系，但 >1000 条分类失真、多处错误被静默丢弃、JSON 失败信封不完整 |
| Test Coverage | 6/10 | 268 个测试与 golden 快照扎实，关键边界（滚动、越界、失败注入）缺位；含墙上时钟性能断言 |
| Maintainability | 7/10 | 模块边界与注释质量好；当前态文档仍描述已删除的 `DirNode`，CHANGELOG 与依赖清单滞后 |

## 3. 范围与方法

| 内容 | 做法 |
|---|---|
| 代码 | 通读 `crates/core`（12,038 行）、`crates/tui`（3,883 行）、`crates/cli`（2,503 行）的全部 `.rs`，含测试模块 |
| 交叉验证 | 对 ratatui 0.3.2 的 `List` 渲染源码逐行核对，确认全局状态作用于切片后的索引空间 |
| 门禁（实测） | `cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0；`cargo test --workspace` 结果 5 + 25 + 180 + 20 + 38 = 268 passed；`node scripts/check-docs.mjs` 通过（59 文档、188 编号） |
| 探针 | 在 `crates/tui/tests/snapshots.rs` 临时加入一个滚动渲染断言，取证后删除；`git status` 确认无残留 |
| 未做 | 未跑 release 构建、heap-bench、Linux 实机、真实 SIGINT 序列与并发压力；相关条目均标注为阅读推断 |

## 4. Recommendations by Priority

### CRITICAL

- **[界面正确性 / 回归]** `crates/tui/src/render.rs:122-197`、`crates/tui/src/render.rs:336-394`、`crates/tui/src/widgets/list_view.rs:24-36`
  - **Issue**：总览与浏览器都先取 `visible_range` 切片（`items[start..end]`），再把 `ListView::state()` 返回的**全局** `ListState` 交给 `render_stateful_widget`。ratatui 把索引解释为相对切片：全局 `selected` 被夹到切片末项，全局 `offset` 被夹到 `len-1`，随后 `.skip(state.offset)` 只渲染一行。
  - **Impact**：列表一旦滚动超过一屏，界面从 18 行塌成 1 行，用户看不到上下文；光标高亮也落在错误的全局行上。这是 RV-08 虚拟化改造后的回归。
  - **Recommendation**：渲染切片时构造局部状态——`offset=0`、`selected=Some(cursor-start)`（光标不在窗口内则 `None`），不要传全局 state；补一个 `End`/`PgUp` 后的 golden 快照，断言整屏行数与高亮位置。
  - **证据（探针）**：60 个子目录按 `End`，期望至少 10 行，实际输出只有 `child-0059` 一行；断言失败信息为 `expected a full viewport after End, got 1`。临时测试已删除。

### HIGH

- **[扫描正确性]** `crates/core/src/scan/mod.rs:289-304` 与 `crates/core/src/scan/mod.rs:482-502`
  - **Issue**：串行遍历把 `visit.children` 全部入队，包括 `mount_skipped == true` 的子目录；并行路径明确用 `let push = !child.mount_skipped` 过滤。`visit_dir` 也不检查该标志。
  - **Impact**：`jobs=1`（单核默认）时跨越挂载点统计大小、文件数与错误，同一棵树的串行/并行结果不一致；实测曾有"深树改遍历顺序"的结论建立在两条路径语义一致的前提上，该前提不成立。现有 `scan_mount_skipped_when_same_filesystem` 只断言没有"目录节点"，而文件不产生目录节点，因此漏检。
  - **Recommendation**：串行路径同样过滤 `mount_skipped`；补 `jobs=1` 与 `jobs=4` 的 parity 测试，断言挂载点的 `direct_files/logical_size` 为 0。【阅读】

- **[并发 / 故障隔离]** `crates/core/src/scan/mod.rs:413-425`、`crates/core/src/scan/mod.rs:458-473`、`crates/core/src/scan/mod.rs:506`、`crates/core/src/scan/mod.rs:517-539`
  - **Issue**：`active` 只在 `visit_dir` 显式返回成功或 `Err` 时 `fetch_sub`；worker 内 panic 不会被 `if let Err` 捕获，计数永久为正，其它 worker 在 `take_dir` 里因"栈空但 active>0"持续 `park_timeout`，主线程又必须等所有 worker finished 才写 `abort`。
  - **Impact**：一次 worker panic 可使整次扫描永久挂起；协调器的 panic 保护（RV-26）在扫描引擎内部无效。debug 构建的计数溢出与自定义 `FsBackend` panic 都能触发。
  - **Recommendation**：用 RAII `ActiveGuard` 保证 unwind 时递减并设置 `abort`，或在 worker 顶层 `catch_unwind` 后统一写 `abort`；主线程发现 finished/panic 时主动唤醒其它 worker；补 `jobs=4` 注入 panic 后有限时间内返回的测试。【阅读】

- **[资源边界]** `crates/cli/src/main.rs:85-87`、`crates/core/src/scan/policy.rs:50-51`、`crates/core/src/scan/policy.rs:68-75`、`crates/core/src/scan/mod.rs:337-345`
  - **Issue**：`MAX_JOBS=64` 的注释声明覆盖"配置与 CLI"，实际只在配置文件校验中使用；CLI 的 `--jobs` 是裸 `Option<usize>`，`resolve_jobs` 原样透传，`walk_parallel` 直接 `Vec::with_capacity(jobs)` 并逐个 spawn。
  - **Impact**：`--jobs 1000000000` 可触发巨量容量预留与线程创建，耗尽内存/句柄；与设计约束冲突。
  - **Recommendation**：clap 层加 `value_parser = 0..=MAX_JOBS`，`resolve_jobs` 再做一次 clamp 或返回 `Result`；补超大值被拒绝的端到端测试。【阅读】

- **[并发状态机]** `crates/core/src/service/coordinator.rs:129-146`、`crates/core/src/service/coordinator.rs:243-255`、`crates/core/src/service/coordinator.rs:303-316`
  - **Issue**：`enqueue` 在加锁**前**检查 `stop`，通过后才在锁内插入队列；`shutdown` 先把 `stop=true` 再 `cancel_all` 清空队列。交错发生时，新任务在 `cancel_all` 之后插入，worker 因 `stop` 立即退出。
  - **Impact**：`enqueue` 返回 `Ok`，任务却永远停在 `queued_or_running`，界面显示 Queued 且后续入队被 `AlreadyScanning` 拒绝，永远没有 `Finished`。
  - **Recommendation**：在获得 `state` 锁后再次检查 `stop`，并把 `stop` 置位与队列清理放进同一临界区；shutdown/join 后再 drain 残留队列并发出取消事件；补可制造该交错时序的测试。【阅读】

- **[并发一致性]** `crates/core/src/service/queries.rs:232-241`、`crates/core/src/service/app.rs:400-411`、`crates/core/src/service/inner.rs:94-101`
  - **Issue**：`reset_cache` 只 `cancel_all` 并等协调器的 active/queue 清空；`scan_blocking` 是公共 API，直接调 `perform_scan`，不进入协调器状态，文件锁只排斥扫描之间、不排斥 `Store::reset`。
  - **Impact**：另一线程的阻塞扫描可与 reset 交错：库被清空后旧扫描继续提交快照，用户看到"已重置"又出现旧数据；极端情况下读到刚被删除的 scan_id。
  - **Recommendation**：所有扫描入口统一登记活跃表，或让 reset 取全局 scan/reset 互斥；更稳妥的是引入 generation/epoch，reset 后拒绝更早启动的提交。【阅读】

- **[数据一致性]** `crates/core/src/service/app.rs:172-181`、`crates/core/src/service/app.rs:185-201`、`crates/core/src/config/watchlist_file.rs:114-131`
  - **Issue**：`add_watch`/`remove_watch` 在释放写锁后才 `persist_watchlist`；落盘失败时内存已变、文件未变。并发调用还会在锁交接后同时写 `watchlist.tmp-{pid}`，同一进程内共享同一临时路径。
  - **Impact**：磁盘满或权限错误造成"运行中有、重启后消失"或"运行中删、重启后回来"；并发 add/remove 可丢失条目。
  - **Recommendation**：校验、内存变更与持久化放入同一写锁临界区，或做成纯函数并在失败时回滚；临时文件加唯一后缀并 fsync 父目录；补失败注入与并发 add 测试。【阅读】

- **[可观测性]** `crates/core/src/domain/error.rs:29-40`、`crates/core/src/storage/sqlite/queries_read.rs:304-316`、`crates/core/src/service/queries.rs:186-190`
  - **Issue**：`ErrorList.by_kind` 保存了完整分类计数，但 `insert_scan` 只写 `errors_total`，`insert_errors` 只写最多 1000 条明细；`error_counts` 再对 `scan_errors` 做 `GROUP BY`。超过 `MAX_STORED_ERRORS` 时分类合计最多 1000，而 `total` 是完整数。
  - **Impact**：大目录权限错误超过 1000 条时，界面/JSON 的分类分布失真，无法判断主导错误类型；25 条错误的现有测试覆盖不到。
  - **Recommendation**：持久化 `by_kind`（独立表或列），读取直接返回；子树刷新按分类做差量；补 1500+ 错误且分类已知的回归测试，断言 `sum(by_kind) == total`。【阅读】

- **[CLI 契约]** `crates/cli/src/main.rs:191-215`、`crates/cli/src/output/json.rs:36-67`、`crates/cli/src/commands/mod.rs:59-98`、`crates/cli/src/commands/mod.rs:481-506`
  - **Issue**：`--json` 下路径解析失败与 `open_service` 失败只写 stderr、没有 `ok:false` 信封；另一方面 `add` 全部失败（退出码 2）与 `scan` 部分失败（退出码 3）仍输出 `ok:true`。
  - **Impact**：脚本按 `ok` 判断会把失败当成功；退出码与信封自相矛盾，与 SIGINT 已有的失败信封行为不一致。
  - **Recommendation**：在 `run` 集中实现 `emit_failure(command, code, message, json)`，覆盖所有启动失败；明确定义 partial success 契约（要么 `ok:false` 带明细，要么文档写清 `ok:true` 仅表示命令跑完、业务失败看 `data.failed`）；补端到端断言。【阅读】

- **[SIGINT 可靠性]** `crates/cli/src/signal.rs:37-43`、`crates/cli/src/main.rs:184-185`、`crates/cli/src/commands/mod.rs:403-417`
  - **Issue**：中断只在 `run` 开始时和 `scan` 的进度回调里检查；`check`/`report`/大 `list` 没有安全点；`scan` 若 SIGINT 落在最后一次进度回调之后、提交之前仍会正常完成。回调里直接 `process::exit(130)`，没有调用 `service.cancel()` 让扫描走不提交的受控路径。
  - **Impact**：130 不稳定；可能与"取消后不提交未完成结果"的设计冲突。注意 `Err(Cancelled)` 目前在 `scan` 里被计入 failed 并返回 3。
  - **Recommendation**：检测到中断先 `service.cancel`，让扫描返回 `Cancelled` 再统一输出信封并退出 130；所有长命令返回后增加安全点；修正 Cancelled 的退出码映射。【阅读，未实测信号时序】

- **[终端生命周期]** `crates/tui/src/lib.rs:40-49`、`crates/tui/src/lib.rs:71-81`、`crates/tui/src/lib.rs:192-211`、`crates/tui/src/lib.rs:218-225`
  - **Issue**：`enable_raw_mode` 成功后，`execute!`、`Terminal::new`、`terminal.size()` 任一步失败都直接 `?` 返回，不恢复终端；`run_fatal_screen` 同样如此；panic hook 只做 `disable_raw_mode` + `LeaveAlternateScreen`，漏了 `DisableBracketedPaste` 与 `show_cursor()`。
  - **Impact**：异常路径把用户留在 raw mode / 备用屏幕，光标不可见或粘贴模式仍开启。
  - **Recommendation**：实现 RAII `TerminalGuard`，在 `Drop` 里统一按 `DisableBracketedPaste → LeaveAlternateScreen → disable_raw_mode → show_cursor` 恢复；正常、错误、panic 三条路径共用。【阅读】

### MEDIUM

- **[取消语义]** `crates/core/src/scan/mod.rs:210-227`、`crates/core/src/scan/mod.rs:559-577`、`crates/core/src/service/coordinator.rs:338-348`、`crates/core/src/service/inner.rs:145-177`：退避 sleep 后发现取消会返回 `EntryErrorKind::Other("scan cancelled")`，根目录路径下被包装成 `RootInaccessible`；提交前也不再检查 token，late-cancel 仍会落库并让调用方同时收到 `cancel() == true` 与 `Finished(Ok)`。改为显式 `Entries/Cancelled/Failed` 枚举，提交前复查 token，并明确 `cancel()` 返回"已请求"还是"已取消"。【阅读】

- **[错误可见性]** `crates/core/src/service/inner.rs:77-92`、`crates/core/src/service/inner.rs:159-177`：`fail_scan` 只处理 `ScanFatalError`，`commit_full_scan`/`apply_subtree_refresh` 的 `StorageError` 直接返回、不记 `last_attempt`。提交失败后界面仍显示上次成功状态且无失败标记。补 best-effort `record_attempt`，两层错误都保留。【阅读】

- **[整数边界]** `crates/core/src/scan/mod.rs:614`、`crates/core/src/scan/mod.rs:650-711`、`crates/core/src/scan/mod.rs:892-894`、`crates/core/src/domain/error.rs:54-56`：`direct_*`、`vanished`、`hardlink_skipped`、字节累加与 `by_kind` 用普通 `+=`，而领域层 `DirTotals::add_assign` 用 `saturating_add`。debug 构建溢出 panic，release 回绕，且与聚合口径不一致。统一饱和加并注入极值测试。【阅读】

- **[API 边界]** `crates/core/src/domain/scan.rs:26-33`、`crates/core/src/service/app.rs:346-359`、`crates/core/src/scan/mod.rs:97-108`：`ScanScope::Subtree { path: String }` 可表示空串、绝对路径与 `..`，公共入口不校验，`root.join(path)` 可直接逃出监控根。即使后续刷新回退为全量，越界遍历已经发生。用 `RelativeSubtreePath` newtype 或在两个公共入口统一拒绝。【阅读】

- **[读一致性]** `crates/core/src/service/app.rs:217-250`、`crates/core/src/service/queries.rs:18-63`：一个视图跨多次 Store 调用（snapshots、history、status、top_files）构造，每次单独加锁与 autocommit；并发提交可让各字段来自不同 scan_id。提供 bundle 查询或跨视图的 read transaction，至少在 scan_id 消失时显式报错而非静默空结果。【阅读】

- **[故障恢复]** `crates/core/src/storage/sqlite/mod.rs:79-99`：`recover_corrupt_database` 先改名主库再逐个改名 `-wal`/`-shm`，中途失败留下半恢复状态；目标名已存在也未区分。先改 sidecar、最后改主库，或失败时回滚；补 WAL rename 失败注入。【阅读】

- **[错误分类]** `crates/core/src/storage/sqlite/mod.rs:49-55`、`crates/core/src/service/mod.rs:19-22`：`SELECT count(*) FROM sqlite_master` 的任何错误都映射成 `StorageError::Corrupt`，而 `--recover-cache` 只对 `Corrupt` 生效。BUSY/LOCKED/CANTOPEN 也可能被引导去做会改名数据库的恢复。按 `rusqlite` 扩展错误码细分。【阅读】

- **[shutdown 契约]** `crates/core/src/service/coordinator.rs:242-255`：`join_within(worker, timeout) && join_within(scheduler, timeout)` 短路——worker 超时时 scheduler 被直接 drop；worker 正常时 scheduler 又拿到完整 timeout，总耗时可接近 `2 * timeout`。用单一 deadline 共享剩余时间。【阅读】

- **[诊断精度]** `crates/core/src/service/inner.rs:111-115`：`File::create` 与 `try_lock` 的所有错误都映射为 `AlreadyScanning`。锁文件权限异常或文件系统不支持 flock 会被误报为"已在扫描中"。区分 `WouldBlock` 与其它 I/O 错误并保留底层原因。【阅读】

- **[界面状态]** `crates/tui/src/app.rs:274-299`、`crates/tui/src/app.rs:376-381`、`crates/tui/src/app.rs:440-443`、`crates/tui/src/app.rs:550-558`、`crates/tui/src/render.rs:423-427`：`notice` 只在成功 add 时清空且优先于进度显示，旧错误会永久遮住状态行；`enqueue_scan`/`remove_watch` 等 `Result` 被 `let _ =` 丢弃；`PgDn` 的 `page += 1` 无上限。给 notice 加类型与过期/确认，用户动作错误写入 notice，分页用 `saturating_add(1).min(max_page)`。【阅读】

- **[阻断错误入口]** `crates/tui/src/app.rs:273-282`、`crates/tui/src/render.rs:588`：设计规定运行中遇到损坏类错误应展示 `Overlay::Fatal` 并提供恢复入口，当前 `Integrity(Err)` 只设一行 notice，`Overlay::Fatal` 除测试与启动屏外没有生产构造点。补运行时损坏态的 golden 与 `r` 恢复键。【阅读】

- **[事件循环]** `crates/tui/src/lib.rs:135`、`crates/tui/src/event.rs:36-68`、`crates/tui/src/event.rs:87-95`：主循环用无超时 `rx.recv()`；输入线程在 `poll/read` 出错时 `break`，但发送端仍被 service 持有、channel 不断开，Tick 也 stopped，`stop()` 永远不会被调用。改 `recv_timeout(200ms)` 并在输入线程异常退出时发显式事件。【阅读】

- **[日志并发]** `crates/cli/src/logging.rs:64-95`、`crates/cli/src/logging.rs:100-108`：轮转只用进程内 `Mutex`，多个 CLI 进程同时写同一数据目录会各自 rename active→backup；rename 成功但重开 active 失败时继续写已改名的旧 fd。用跨进程锁，并只在成功打开新 active 后提交轮转状态。【阅读】

- **[测试可靠性]** `crates/tui/tests/snapshots.rs:870-883`、`crates/tui/tests/snapshot_support/mod.rs:78-85`、`crates/core/src/service/tests.rs:159-164`：普通测试里用 `Instant` 断言 50,000 行、20 帧平均 <16ms，CI/慢机器易 flaky；`UPDATE_SNAPSHOTS` 只要变量存在就覆写快照（`0` 也会），误设会掩盖回归；多处仍用 `sleep` 轮询对齐并发状态。性能断言移入 ignored/benchmark，开关严格判 `== "1"`，同步改用通知式等待。【阅读】

- **[文档漂移]** `docs/architecture.md:188`、`docs/design/scanning.md:96`、`docs/design/scanning.md:141-159`、`README.md:105`、`README.md:117`、`docs/development/dependencies.md:22-41`、`CHANGELOG.md:5-9`、`docs/spec.md:155`：当前态设计文档仍写已删除的 `DirNode`；README 两处写 `top_files.count` 允许 `1..=100`，实际与规格均为 `0..=100`；依赖清单对 `tracing`/`serde`/`jiff`/`criterion` 的描述与 manifests 不符；`Unreleased` 未登记 v0.2.2 后的 5 笔用户可见改动；spec 全局选项缺 `--recover-cache`。按当前代码逐篇同步，历史评审记录保留原文。【阅读】

### LOW

- **[进度口径]** `crates/core/src/scan/mod.rs:693-694`、`crates/core/src/scan/mod.rs:710-711`、`crates/core/src/scan/mod.rs:753-756`、`crates/core/src/scan/mod.rs:789-792`：统计在 `blocks == None` 时用 `stat.size`，进度字节却用 `stat.blocks.unwrap_or(stat.size) * 512`，替代 backend 上进度膨胀 512 倍。抽公共 helper 统一口径。【阅读】
- **[配置摘要]** `crates/core/src/config/digest.rs:19-31`：`patterns.join(",")` 让 `["a,b"]` 与 `["a", "b"]` 碰撞，含逗号的合法 glob 可能被误判为配置未变、错误显示增减量。改长度前缀或稳定序列化。【阅读】
- **[不变量保护]** `crates/core/src/accounting/aggregate.rs:13-22`：非法 `parent_id` 静默 `continue`，公开函数返回看似成功却 totals 错误。返回 `Result` 或收窄为 `pub(crate)` 并加 `debug_assert!`。【阅读】
- **[最小接口]** `crates/core/src/service/coordinator.rs:257-262`：`queued_count` 注释明确"for test assertions"，但类型与方法都是 public。改 `#[cfg(test)]` 或 `pub(crate)`。【阅读】
- **[主题与文案]** `crates/tui/src/theme.rs:60-75`、`crates/tui/src/render.rs:150-168`、`crates/tui/src/render.rs:476-486`、`crates/tui/src/strings.rs:108`：`Warning`/`Estimated` 角色定义未使用，排序菜单显示 `SizeDesc` 等 Debug 文本，帮助未列 `PgUp/PgDn`。补 `SortKey::label()`、按行应用样式、更新帮助。【阅读】
- **[Lint 配置]** `Cargo.toml:9-10` 与各 crate 的 `[lints] workspace = true`：`[workspace.lints]` 为空表，实际约束来自 core/tui 顶层属性，CLI 没有同等 deny。填入实际规则或删除空表并在规范中说明。【阅读】
- **[信息密度]** `crates/tui/src/render.rs:535-586`、`crates/tui/src/render.rs:616-637`、`crates/tui/src/app.rs:218-221`：详情弹层未显示已有的规范路径、覆盖配置、扫描起止与耗时、配置摘要；窄终端只有"过小"一档，60–79 列与 40–59 列仍用完整列集截断。按数据分层补齐并按宽度分档隐藏列。【阅读】

## 5. Technical Debt Inventory

| ID | 债务 | 规模 | 备注 |
|---|---|---|---|
| TD-A | 修复虚拟化局部状态并补滚动 golden | S | CRITICAL；约 6 行代码 + 2 个快照 |
| TD-B | 扫描并发收口：panic guard、shutdown 竞态、late-cancel、统一 timeout | M | 涉及引擎与协调器，需可复现的时序测试 |
| TD-C | 资源与整数边界：`--jobs` clamp、饱和累加、进度口径 | S | 三条独立小改，可一批验证 |
| TD-D | 数据一致性：watchlist 原子落盘、reset epoch、提交失败记录、错误分类持久化 | L | 触碰持久化格式与公共 API，需迁移与回归 |
| TD-E | CLI 契约统一：JSON 失败信封、SIGINT 取消、warnings 输出 | M | 需先定 partial success 的语义 |
| TD-F | 终端生命周期 RAII 与错误屏恢复入口 | S | 正常/错误/panic 三路径共用 |
| TD-G | 文档、CHANGELOG、依赖清单与键位同步 | S | 纯文档，注意保留历史评审原文 |
| TD-H | 测试可靠性改造：去墙上时钟断言、严格 `UPDATE_SNAPSHOTS`、通知式同步 | S | 先补能失败的测试再改实现 |
| TD-I | 类型化边界：`RelativeSubtreePath`、`ErrorList` 分类计数 | M | 属 P3 改造，需评估公开 API 影响 |

## 6. Quick Wins

1. `render.rs` 两处列表改用局部 `ListState`，配合一个滚动 golden；这是唯一已实测复现的问题，收益最大。
2. `--jobs` 加 clap `value_parser = 0..=64`，并在 `resolve_jobs` 二次 clamp。
3. 串行遍历过滤 `mount_skipped`，与并行路径对齐；加 `jobs=1/4` parity 测试。
4. `snapshot_support` 严格判断 `UPDATE_SNAPSHOTS == "1"`，避免误设静默覆写 golden。
5. 把 `ErrorList.by_kind` 随扫描落库，先加断言 `sum(by_kind) == total` 的失败测试。
6. 同步 README 的 `top_files.count = 0..=100` 与 `CHANGELOG` 的 `Unreleased` 条目。

## 7. Strengths

- **分层依赖保持干净**：`Clock` 下沉到 `domain` 后，`scan/` 与 `storage/` 不再引用 `service`；生产 crate 顶层 `forbid(unsafe_code)`、`deny(unwrap/expect)` 真实生效。
- **扫描引擎的核心不变量扎实**：聚合的随机树对照、父先于子、取消时机、硬链接去重、Top-N 确定性收尾都有测试；计量口径此前已与 `du` 逐字节核对。
- **SQLite 写事务边界统一**：commit、subtree refresh、attempt、delete、reset、migration 全部 `BEGIN IMMEDIATE`；两份快照先清引用再删旧，保留策略有连续提交的测试。
- **时钟注入贯彻到位**：扫描起止、失败 attempt、界面显示都经注入 `Clock`，已有固定时钟回归测试。
- **测试基建真实可用**：golden 快照是完整文本 + 样式清单比对，随机 watch id 被归一化；此前把快照加一行确实让测试失败。
- **CI 与分支约定落地**：workflow 仅 `workflow_dispatch`、仅 `ubuntu-latest`，四步门禁齐全，未声称 macOS 矩阵。

## 8. 未验证项与局限

| 项目 | 状态 | 说明 |
|---|---|---|
| 并发竞态类发现 | 未实测 | shutdown/enqueue、reset/scan_blocking、worker panic 均为源码阅读推断，需先写能失败的时序测试 |
| SIGINT 与终端恢复 | 未实测 | 未发真实信号、未构造终端读错误；相关级别按代码证据给出 |
| Linux / release 构建 | 本轮未跑 | 本次只跑 debug 全量门禁；跨平台结论沿用既有验收记录 |
| 内存预算 | 未跑 | 未运行 heap-bench，不声称 A/B 阈值当前是否仍满足 |
| 结论有效期 | 仅对 `80c1c94` | 换提交或平台需重新取证；探针已撤销，工作区干净 |
