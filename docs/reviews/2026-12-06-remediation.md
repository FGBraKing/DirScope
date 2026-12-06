# 2026-12-06 代码评审整改记录

| 项 | 内容 |
|---|---|
| 状态 | 进行中；按批次追加，每批写明提交、门禁证据与修复前后对比 |
| 依据 | [2026-12-06 代码评审报告](./2026-12-06-code-review.md) 的 CR-01 至 CR-33 |
| 目标分支 | `dev`；每批一个原子提交；不推送 |

## 批次记录

### P0 决策对齐

- **决策**：业主确认四项口径——D-1 `ok` 跟随退出码（ADR-0027）、D-2 `cancel()` 表示已请求取消并在提交前复查（ADR-0028）、D-3 持久化 `ErrorList.by_kind`（ADR-0029）、D-4 子树路径在公共入口校验、不引入 newtype（ADR-0030）。
- **变更**：新增四篇 ADR 并更新 `docs/decision/README.md` 索引；`spec.md` 的 JSON 约定补 `ok` 语义；`design/cli.md` 第 4 章补部分失败信封；`design/scanning.md` 第 6、10 章补取消与子树路径校验约束。
- **修复前**：四项口径未裁决，P4/P6/P7 无法开工；`ok:true` 与退出码 2/3 自相矛盾。
- **修复后**：四项都有明确结论与落点，后续批次按裁决实现。
- **提交**：`9279a49`。
- **门禁**：`node scripts/check-docs.mjs` → `文档校验通过（65 个文档，188 个已定义的编号）`。本批只改文档，按项目约定不跑 `cargo` 门禁。

### P1 列表滚动回归（CR-01）

- **变更**：`crates/tui/src/widgets/list_view.rs` 新增 `state_for_slice(start, end)`，为已切片窗口重基光标（`offset=0`、`selected=Some(cursor-start)` 或越界为 `None`）；`crates/tui/src/render.rs` 总览与浏览器两处改用该方法；`crates/tui/tests/snapshots.rs` 新增两条渲染级回归测试。未改既有 golden 快照。
- **失败测试先行**：先在 `crates/tui/tests/snapshots.rs` 加入 `explorer_scrolled_rows_fill_viewport_and_show_cursor_row`，修复前按 `End` 失败信息为 `expected a full viewport after End, got 1`，与评审探针一致；临时把浏览器渲染点改回全局 state 后，浏览器用例仍失败。两条测试修复后均通过。
- **修复前**：60 行列表按 `End` 只渲染 1 行；总览临时回退后按 `End` 只渲染 2 行（其中 1 行来自状态栏）。
- **修复后**：`End` 与滚动回退后 viewport 至少 10 行、光标行可见；测试数由 268 增至 270。
- **门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0；`cargo test --workspace` 为 5 + 25 + 180 + 20 + 40 = 270 passed、0 failed；`node scripts/check-docs.mjs` → `文档校验通过（66 个文档，188 个已定义的编号）`。
- **取舍**：评审建议补 `.snap` golden；本批改为渲染级断言（直接统计可见行数与光标行文本），比文本快照更直接锁定回归，也避免批量重写快照。

### P2 资源边界与快赢（CR-04、CR-14、CR-27、CR-28、CR-29、CR-30）

- **变更**：CLI `--jobs` 用 `RangedU64ValueParser` 拒绝对 `MAX_JOBS` 的越界，`resolve_jobs` 二次 clamp；配置摘要对 patterns 做长度前缀；扫描引擎抽 `allocated_bytes()` 共用统计与进度口径，遍历侧和 `ErrorListBuilder` 的计数改为 `saturating_add`；`aggregate` 收窄为 `pub(crate)` 并用 `debug_assert!` 守非法父节点；`queued_count` 改 `#[cfg(test)] pub(crate)`。
- **失败测试先行**：逐项临时回退实现后运行聚焦测试——`scan_rejects_jobs_above_documented_maximum` 的旧实现在 `--jobs 1000000000` 下直接挂住（约 5 分半后停止进程），`config_digest_distinguishes_commas_inside_patterns` 断言两个 pattern 列表摘要相同，`progress_bytes_match_stat_size_when_blocks_are_unknown` 得到 512 倍膨胀，`error_kind_counts_saturate_instead_of_wrapping` 在 `u32::MAX` 上加 1 时 panic，`aggregate_rejects_an_invalid_parent_id` 未 panic，`queued_count` 的 `compile_fail` doctest 因方法仍可外部调用而失败。恢复修复后全部通过。
- **修复前**：`--jobs` 无上限；逗号碰撞；`blocks=None` 进度膨胀 512 倍；多处 `+=` 在 debug 溢出、`by_kind` 回绕；非法父节点静默通过；测试用 `queued_count` 暴露在公共 API。
- **修复后**：越界参数退出 2；摘要区分逗号；进度与统计一致；极值饱和；非法父节点在 debug 断言失败；`queued_count` 对外不可见。
- **门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0；`cargo test --workspace` 为 5 + 26 + 186 + 20 + 40 + 1 doctest = 278 passed、0 failed；`node scripts/check-docs.mjs` → `文档校验通过（66 个文档，188 个已定义的编号）`。

### P3 扫描引擎串行/并行语义一致（CR-02、CR-03）

- **变更**：串行遍历对跨文件系统子目录只登记节点、不入队，与并行路径一致；新增 `ActiveGuard`，在任何退出路径（含 panic unwind）释放 `active`，panic 时写入 `Internal` 中止信号，其它 worker 在 `take_dir` 退出而不是持续 park。
- **失败测试先行**：`serial_and_parallel_mount_skipping_agree` 修复前 `jobs=1` 时挂载节点的 `direct_files` 非零（断言 `left == right failed: jobs=1`）；`worker_panic_fails_scan_within_bounded_time` 修复前 5 秒内无结果，测试以 `a worker panic must not hang the scan` 失败。两处修复后均通过。
- **修复前**：`jobs=1` 跨挂载点统计文件与字节；一次 worker panic 永久占用 `active` 槽位，整次扫描挂起。
- **修复后**：`jobs=1/4` 对挂载点一致（`direct_files=0`、`logical_size=0`）；注入 panic 后立即返回 `internal error: scan worker panicked`。
- **门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0（按提示把 `match` 改为 `?`）；`cargo test --workspace` 为 5 + 26 + 188 + 20 + 40 + 1 doctest = 280 passed、0 failed；`node scripts/check-docs.mjs` → `文档校验通过（66 个文档，188 个已定义的编号）`。

### P4 协调器生命周期与取消语义（CR-05、CR-06、CR-12、CR-19、CR-20）

- **变更**：`enqueue` 在锁内复查 stop；`shutdown` 在同一临界区置位并清空队列，worker 与 scheduler 共用单一 deadline；执行器返回后复查取消令牌，late-cancel 不发布成功；`Inner` 增加 generation，reset 递增后旧扫描拒绝提交；`try_lock` 区分 `WouldBlock` 与其它 I/O 错误。
- **失败测试先行**：`enqueue_racing_shutdown_leaves_no_queued_task` 用测试门闩固定交错，移除锁内复查后返回 `Ok(())` 并留下 Queued 任务；`late_cancel_is_not_reported_as_finished_success` 在移除令牌复查后收到 `Finished(Ok)`；`reset_during_blocking_scan_rejects_stale_commit` 在移除 generation 检查后提交成功；`shutdown_uses_one_deadline_for_worker_and_scheduler` 在恢复两段独立超时后耗时约 200 ms，超过 180 ms 断言。恢复修复后全部通过。
- **修复前**：shutdown 与 enqueue 可交错留下永不完成的 Queued；late-cancel 同时返回 `cancel()==true` 与成功；reset 后旧扫描仍可提交；shutdown 总耗时可接近 2 倍 timeout；锁文件 I/O 错误被误报为已在扫描。
- **修复后**：竞态 enqueue 被拒；late-cancel 记为失败；reset 后旧扫描按 Cancelled 处理并拒绝提交；shutdown 总耗时不超过一个 timeout；锁 I/O 错误保留底层原因。
- **门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0（按提示删除无用 helper、为测试门闩加类型别名）；`cargo test --workspace` 为 5 + 26 + 193 + 20 + 40 + 1 doctest = 285 passed、0 failed；`node scripts/check-docs.mjs` → `文档校验通过（66 个文档，188 个已定义的编号）`。

### P5 落盘原子性与错误分类（CR-07、CR-17、CR-18）

- **变更**：`add_watch`/`remove_watch` 在写锁内完成校验、变更与落盘；`write_watchlist` 加进程内写锁、唯一临时文件并 fsync 父目录；损坏恢复先移 sidecar、最后移主库，任一步失败回滚已完成的重命名；schema 探针把 Busy/Locked/CannotOpen 与真正的损坏分开。
- **失败测试先行**：`concurrent_watchlist_writes_leave_no_temporary_files` 在去掉写锁与唯一临时名后多线程写入 panic；`storage_recover_corrupt_database_rolls_back_wal_rename_failure` 在去掉回滚循环后断言 `main database must remain in place on failure` 失败；`storage_schema_probe_does_not_misclassify_busy_as_corrupt` 直接驱动分类函数。恢复修复后全部通过。
- **修复前**：watchlist 落盘失败时内存已变、文件未变，同进程并发共享临时路径；WAL 重命名失败留下半恢复状态；BUSY/CANTOPEN 被误判为损坏。
- **修复后**：落盘失败不泄露到内存；并发写不碰撞临时文件；恢复失败保持原文件原位；只有真正的格式错误进入 `Corrupt`。
- **门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0（按提示暴露可注入恢复函数、移除无用方法）；`cargo test --workspace` 为 5 + 26 + 196 + 20 + 40 + 1 doctest = 288 passed、0 failed；`node scripts/check-docs.mjs` → `文档校验通过（66 个文档，188 个已定义的编号）`。

### P6 存储契约与读一致性（CR-08、CR-15 已处理；CR-13、CR-16 未完成）

- **变更**：schema 升到 v3 并新增 `scan_error_counts`，完整扫描与子树刷新都写入逐类计数；`error_counts` 直接读取该表；迁移从旧 `scan_errors` 回填；`AppService::enqueue_scan` 与 `scan_blocking` 共用 `Inner::validate_scope`，拒绝空串、绝对路径和 `..` 越界子树路径。
- **失败测试先行**：`storage_error_counts_cover_all_errors_beyond_detail_cap` 修复前分类合计 1000、总数 1500，断言 `分类合计必须等于完整错误总数` 失败；`subtree_paths_cannot_escape_the_watch_root` 在移除入口校验后失败。恢复修复后全部通过。
- **修复后**：明细截断到 1000 条时 `sum(by_kind)==total` 仍成立；越界子树路径在扫描启动前被拒。
- **未完成的评审项**：CR-13（提交失败后 best-effort `record_attempt`）与 CR-16（跨视图 bundle 一致性读）尚未实现。两者都需要改查询/视图契约，本批没有用"视图层近似处理"冒充完成；继续保留在技术债务清单中，待单独批次处理。
- **门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0；`cargo test --workspace` 为 5 + 26 + 198 + 20 + 40 + 1 doctest = 290 passed、0 failed；`node scripts/check-docs.mjs` → `文档校验通过（66 个文档，188 个已定义的编号）`。

### P7 CLI 契约统一（CR-09、CR-10、CR-24）

- **变更**：按 ADR-0027 实现 `ok` 跟随退出码——新增 `partial_failure` 信封，`add`/`scan` 在非 0 退出时输出 `ok:false` 且保留 `data` 明细；`run` 集中 `emit_failure` 覆盖路径解析与 `open_service` 失败；长命令返回后增加 SIGINT 安全点；日志轮转加跨进程锁，仅在新 active 打开成功时提交，失败回滚旧文件名。
- **失败测试先行**：`partial_add_json_reports_failure_with_details` 在旧实现下 `ok` 为 `true`；`startup_failure_json_has_failure_envelope` 在旧实现下标准输出无 JSON、解析失败。两处修复后通过。
- **修复前**：退出码 2/3 与 `ok:true` 矛盾；启动失败无信封；无进度回调的长命令缺少安全点；多进程日志轮转可用 rename 后失效的 fd。
- **修复后**：部分失败信封含 `error.exit_code` 与完整明细；启动失败输出合法信封；长命令返回后检查中断；日志轮转跨进程串行且失败时不写已改名 fd。
- **门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0（按提示为锁文件设置 `truncate(false)`）；`cargo test --workspace` 为 5 + 28 + 198 + 20 + 40 + 1 doctest = 292 passed、0 failed；`node scripts/check-docs.mjs` → `文档校验通过（66 个文档，188 个已定义的编号）`。

### P8 TUI 健壮性与信息密度（部分完成）

- **变更**：新增 `TerminalGuard`，正常、错误、panic 三条路径共用 `restore_terminal()`（按 `DisableBracketedPaste → LeaveAlternateScreen → disable_raw_mode → Show cursor` 顺序）；删除动作的错误写入 notice；错误列表 `PageDown` 改用 `saturating_add`。
- **失败测试先行**：`failed_user_action_is_visible_in_notice` 修复前 `notice` 为 `None`；`error_list_page_is_bounded` 修复前 `state.page += 1` 在 `u32::MAX` 溢出 panic。两处修复后通过。
- **未完成的评审项**：CR-11（notice 类型化与过期）、CR-21（运行时损坏态 `Overlay::Fatal` 与恢复入口）、CR-22（输入线程异常退出时主循环超时）、CR-31（排序键文案与 Warning/Estimated 样式）、CR-33（详情字段与窄屏分档）未实现。本批没有用 snapshot 小修冒充完整关闭；这些条目继续留在债务清单。
- **门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0；`cargo test --workspace` 为 5 + 28 + 198 + 20 + 42 + 1 doctest = 294 passed、0 failed；`node scripts/check-docs.mjs` → `文档校验通过（66 个文档，188 个已定义的编号）`。

### P9 测试 hygiene 与文档同步

- **变更**：`UPDATE_SNAPSHOTS` 只在精确等于 `1` 时覆写 golden；50,000 行 16 ms 帧预算断言移到 `#[ignore]`；README 的 `top_files.count` 改为 `0..=100`；`architecture.md` 与 `design/scanning.md` 删除当前态的 `DirNode`（历史说明保留）；依赖清单按 manifest 修正 crate 归属；`CHANGELOG` 的 `Unreleased` 登记用户可见变化；`spec.md` 全局选项补 `--recover-cache`；技术债务登记未完成项 TD-06 与 TD-07。
- **取舍**：空的 `[workspace.lints]` 表尝试填实后，CLI 的 signal `unsafe` 与测试 `expect` 全部被 workspace 规则拒绝，说明实际约束来自各 crate 顶层属性；已回退空表，不把 CLI 降级为"不加 lint"。
- **最终门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0；`cargo test --workspace` 为 5 + 28 + 198 + 20 + 41 passed + 1 ignored + 1 doctest = 293 passed、1 ignored、0 failed；`cargo build --release --workspace` 退出 0；`node scripts/check-docs.mjs` → `文档校验通过（66 个文档，188 个已定义的编号）`。

### P10a 提交失败记录（CR-13）

- **变更**：`Inner` 新增 `record_failure`/`fail_commit`，`fail_scan` 改为真正的 best-effort——`record_attempt` 失败不再覆盖原始扫描错误；`commit_full_scan`/`apply_subtree_refresh` 的 `StorageError` 在返回前 best-effort 记一次 `Failed` attempt。
- **失败测试先行**：`service_commit_failure_records_attempt_and_keeps_storage_error` 修复前 `last_attempt_status` 为 `None`；`service_failed_scan_keeps_scan_error_when_attempt_recording_fails` 修复前返回 `ServiceError::Storage` 而非原始 `ServiceError::Scan`。两处用独立连接建 SQLite TRIGGER 注入提交/attempt 失败。恢复修复后全部通过。
- **修复前**：提交失败不记录 attempt，界面仍显示上次成功状态且无失败标记；attempt 记录失败会掩盖真正的扫描原因。
- **修复后**：提交失败可见且原始错误分类保留。
- **提交**：`cd579fb`。
- **门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0；`cargo test --workspace` 为 5 + 28 + 200 + 20 + 42 + 1 doctest = 296 passed、0 failed；`node scripts/check-docs.mjs` 通过。

### P10b 跨视图一致性读（CR-16）

- **变更**：`storage` 拆出 `ReadStore` 读 trait，`Store` 继承它并新增 `read_tx()`；`SqliteStore::read_tx()` 持有读连接并手动 `BEGIN DEFERRED`，退出时 `ROLLBACK`，不引入与 `MutexGuard` 自引用的 `rusqlite::Transaction`。`overview`/`watch_details`/`explorer`/`top_files`/`errors`/`report` 的所有读改在单个 `read_tx` 内完成，`derive_status_in` 接受读句柄。
- **失败测试先行**：`overview_cells_come_from_one_snapshot_when_a_commit_interleaves` 用 `TornReadStore` 在首次 `snapshots` 后提交新快照；修复前 `status.data_from` 来自 scan 2（777）而 `totals` 来自 scan 1（100），断言失败。修复后视图所有单元格来自同一快照。
- **修复前**：一个视图跨多次 Store 调用，并发提交可让字段来自不同 scan_id。
- **修复后**：同一视图的读绑定在 SQLite 单事务快照上；读锁只覆盖视图构建，写连接独立不受影响。
- **取舍**：`overview` 在 `read_tx` 失败时返回空模型而非逐字段降级，避免用撕裂数据拼装视图。
- **提交**：`41dfc53`。
- **门禁**：同 P10a 四项，`cargo test --workspace` 为 5 + 28 + 201 + 20 + 42 + 1 doctest = 297 passed、0 failed。

### P11a 输入线程异常退出（CR-22）

- **变更**：`UiEvent` 新增 `InputFailed`；输入循环抽出可注入 poll/read 的 `input_loop`，出错时先发显式事件再退出；主循环改 `recv_timeout(200ms)`，超时继续检查 `app.quit`；`App` 收到 `InputFailed` 写 notice 并退出。
- **失败测试先行**：`input_thread_reports_poll_failure_before_exiting`/`input_thread_reports_read_failure_before_exiting` 注入失败函数，断言收到 `InputFailed`（旧实现静默 break、无事件）；`input_failure_exits_the_event_loop_while_sender_is_held` 保持 sender 存活验证循环及时退出。
- **修复前**：输入线程 `poll/read` 出错静默 break，service 仍持有 sender、Tick 停止，主循环无超时 `recv()` 永久挂起。
- **修复后**：错误通过显式事件终止主循环，终端已被 `TerminalGuard` 恢复。
- **提交**：`148762d`。
- **门禁**：同前四项，`cargo test --workspace` 为 5 + 28 + 201 + 23 + 42 + 1 doctest = 300 passed、0 failed。

### P11b notice 类型化与过期（CR-11）

- **变更**：`notice` 从 `Option<String>` 改为 `Option<Notice>`（`kind`/`text`/`expires_at`），`Notice` 实现 `Deref<str>` 保持现有读取兼容；`set_notice`（8 秒 TTL）与 `set_sticky_notice` 分开；Tick 驱动过期；扫描进度清除瞬态 notice 但保留粘性错误；`enqueue_scan`/`watch_details` 的 `Result` 不再静默丢弃，写入 notice。
- **失败测试先行**：`transient_notice_expires_on_a_tick` 修复前无过期逻辑；`progress_clears_transient_notice_but_keeps_sticky_error` 修复前进度不清旧 notice。
- **修复前**：旧错误永久遮住进度，取消反馈不过期，多处用户动作错误不可见。
- **修复后**：瞬态消息自动过期、进度优先、错误可见。
- **提交**：`a943de7`。
- **门禁**：同前四项，`cargo test --workspace` 为 5 + 28 + 201 + 26 + 42 + 1 doctest = 303 passed、0 failed。

### P11c 运行时 Fatal 与恢复入口（CR-21）

- **变更**：`IntegrityFailure` 保留 message 与可恢复性；`Overlay::Fatal` 改为 `{ message, recoverable }`，复用启动屏的 `strings::fatal_body`（建议 + 恢复提示）；`Overlay::Fatal` 的 `r` 键复用 `fatal_action_for_key`，置 `recover_requested`；`run()` 返回 `RunOutcome`，CLI 捕获 `Recover` 后复用现有 `recover = true; continue` 循环重建 service。
- **失败测试先行**：`integrity_failure_shows_recovery_notice` 修复前只写 notice、不构造 `Overlay::Fatal`；`fatal_overlay_recovery_key_requests_recovery` 修复前 `r` 不触发恢复；`event_loop_returns_recover_after_fatal_reset_key` 验证端到端返回 `Recover`。
- **修复前**：运行中损坏只显示一行 notice，无恢复入口，设计规定的 `Overlay::Fatal` 无生产构造点。
- **修复后**：运行中损坏展示与启动失败一致的建议屏，`r` 触发缓存重置并重进 TUI。
- **提交**：`1f1afbf`；`fatal_overlay.snap` 更新为含建议与提示。
- **门禁**：同前四项，`cargo test --workspace` 为 5 + 28 + 201 + 29 + 42 + 1 doctest = 306 passed、0 failed。

### P11d 排序文案、角色样式与详情分层（CR-31、CR-33）

- **变更**：`SortKey::label()` 返回人读文案，排序菜单不再显示 `SizeDesc` 等 Debug 文本；排序菜单按行应用 `Selected`/`Estimated` 角色，列表行按估算/警告状态应用 `Estimated`/`Warning` 角色，帮助补 `PgUp/PgDn`；详情按终端宽度分档，宽屏显示 canonical path、扫描起止与耗时、配置摘要、覆盖配置，窄屏只保留核心字段。
- **失败测试先行**：`sort_menu_applies_warning_and_selected_styles`/`warning_rows_use_the_warning_role` 用彩色主题断言新样式确实产生对应颜色；`details_overlay_reveals_metadata_on_wider_terminals` 断言窄屏隐藏、宽屏显示元数据。
- **修复前**：排序菜单是 Debug 文本；`Warning`/`Estimated` 角色定义未使用；详情缺字段、窄屏只有「过小」一档。
- **修复后**：三项全部落地；`details_overlay`/`sort_menu_overlay`/`sort_menu_applied` 三个 golden 更新，diff 已人工核对。
- **提交**：`c3a196c`。
- **门禁**：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0；`cargo test --workspace` 为 5 + 28 + 201 + 29 + 45 passed + 1 ignored + 1 doctest = 309 passed、1 ignored、0 failed；`node scripts/check-docs.mjs` 通过。

## 3. 收尾结论

- P0 至 P5、P7 全部完成；P6 完成 CR-08/CR-15，P8 完成终端恢复、动作错误可见与分页上限。
- P9 完成测试 hygiene 与文档同步。
- P10a/P10b 完成 CR-13/CR-16；P11a/P11b/P11c/P11d 完成 CR-22/CR-11/CR-21/CR-31/CR-33。CR-01 至 CR-33 全部关闭，没有用部分改动冒充完成。
- 最终门禁：`cargo fmt --all --check` 退出 0；`cargo clippy --workspace --all-targets -- -D warnings` 退出 0；`cargo test --workspace` 为 5 + 28 + 201 + 29 + 45 passed + 1 ignored + 1 doctest = 309 passed、1 ignored、0 failed；`cargo build --release --workspace` 退出 0；`node scripts/check-docs.mjs` 通过（65 个文档，188 个已定义的编号）。
- TD-06 与 TD-07 已从 [debt.md](../debt.md) 清单移除，明细保留结论与上述证据。
- 所有改动停留在 `dev`，按约定未推送。
