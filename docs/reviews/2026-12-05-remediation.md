# DirScope MVP 评审处理记录

| 项 | 内容 |
|---|---|
| 状态 | 完成（2026-12-05）；遗留项见第 5 章 |
| 日期 | 2026-12-05 |
| 被处理的评审 | [MVP 评审报告](./2026-12-05-mvp-review.md) 的 39 条评审项 |
| 依据 | [基准报告](./2026-12-05-benchmark.md) 的实测数据、[ADR-0016](../decision/0016-mvp-review-remediation.md) 的 14 项决定 |

## 1. 文档定位

本文回答"**评审项是怎么关掉的，证据在哪里**"。评审项的编号 `RV-xx`、现象与原始证据在评审报告里，这里只引用；要不要改、先改哪个由 ADR-0016 定。

## 2. 处理原则


1. **先止血，再补功能，再整理结构，最后回到原计划。** 会丢数据、会让程序不可用的问题优先于一切。
2. **每个缺陷先有一条能复现它的失败测试，再修。** 这是 quality-gates.md 第 3 章已有的规则；评审时写的 19 个探针可以直接改造成回归测试。
3. **完成标志是可复核的证据，不是勾选框。** quality-gates.md 第 2 章要求"步骤完成的核对结果要贴出真实的输出"，本次评审发现的缺口恰恰来自没有执行这一条（RV-37）。
4. **涉及界面的批次必须在真实终端里操作一遍。** 伪终端与 `TestBackend` 只作为自动化补充。RV-01 在真实终端里按一次 `q` 就能发现。
5. **只优化实测出来的瓶颈**（task.md §12）。浅层树的扫描热路径不在其列；遍历顺序是已经实测出来的瓶颈（RV-38），不优化代码本身，只改顺序。
6. **改规格的走决策记录，不回改旧记录。** 新暴露的未决问题先列在第 7 章，业主确认后移入 oq.md。

规模标注：**小** 指局部修改、不动接口；**中** 指跨两三个模块、需要新增测试；**大** 指涉及设计变更或新增模块。

## 3. 执行记录

完成标志按原则 3 附证据。提交号在 `dev` 分支的历史里。


完成标志按原则 3 附证据。每个批次收口时在这里追加一段，记录提交、真实输出与遗留项。

**5-0a 止血（已完成，2026-12-05）**

| 评审项 | 提交 | 证据 |
|---|---|---|
| RV-01 | `92a4e82` | `cargo test -p dirscope-tui`：3 个新增/相关单测通过（含"服务存活时 1 秒内停止线程"）；伪终端实测空闲 `q`、扫描中 `q`+`y`、扫描中 Ctrl-C 三种情况退出码均为 0，输出含 `?1049l`、`?2004l`、`?25h` 表示终端已恢复 |
| RV-02 | `da6aba5` | `App::refresh_scope("a/x") == ScanScope::Full`；README 与 spec 已标注暂按全量刷新 |
| RV-03 | `12bea65` | 回归测试修复前失败（`Ok(Incomplete, 0, 1)` 覆盖快照），修复后 `cargo test -p dirscope-core` 全绿；`cargo clippy -p dirscope-core --all-targets -- -D warnings` 通过 |
| RV-04 | `09d33af` | 回归测试修复前失败（合计 300，期望 100），修复后通过 |
| RV-05 | `9855b81` | 两条测试修复前失败（摘要为空、`jobs` 改变摘要），修复后通过 |

`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 在 5-0a 收口时全部通过。RV-02 的根治留在 5-0d。

**5-0b 配置与状态如实（已完成，2026-12-05）**

| 评审项 | 提交 | 证据 |
|---|---|---|
| RV-06、RV-13 | `613163a` | 新增 `DisplayPreferences` 贯通两个展示层；`service_explorer_percent_follows_configured_size_basis`、`storage_data_dir_from_config_is_used`、`text_output_uses_display_units_and_precision`、`theme_reaches_renderer_and_respects_color_switches` 等测试通过 |
| RV-09 | `4995469` | `service_stale_status_uses_configured_threshold` 修复前为 `Complete`、修复后为 `Stale`；TUI 的 Stale 以警告色标记 |
| RV-10 | `9979178` | `service_symlink_root_status_is_not_missing` 修复前为 `Missing`，修复后通过 |
| RV-12 | `0ad192a` | `scan_failure_reports_reason_and_real_state`：退出码 3、JSON 的 `state=failed` 且 `reason` 非空 |
| RV-14 | `f0ba724` | `recover_cache_does_not_touch_newer_schema`、`storage_recover_corrupt_database_renames_wal_and_shm` 通过 |
| RV-15 | `0b3d63d` | `30m`/`90m`/`1h30m` 解析、真实行列号、未知键与预留键告警四类测试通过 |
| RV-20 | `97d98a5` | `status_contract_and_sort_validation`、`scan_accepts_unnormalized_path`、`report_prints_watch_path_and_unscanned_marker` 通过；`add` 全失败按决策 7 返回 2 |

5-0b 收口时 `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace` 全绿（core 115、CLI 16、TUI lib 5、快照 15）。RV-11（文件锁）属于 5-0c，RV-16/RV-17 属于 5-0d。

**5-0c 界面达到 P0（已完成，2026-12-05）**

| 评审项 | 提交 | 证据 |
|---|---|---|
| RV-08 | `b64ad07` | `visible_range_is_bounded_by_height_not_total_len`、`cursor_stays_visible_while_moving_through_many_rows`、`list_height_matches_screen_layout_chrome` 通过；500 行时只构造不超过 18 行 |
| RV-07 | `b64ad07` | 12 项新增/增强测试覆盖进度与取消、详情与错误列表内容、列与标记、三种空状态、失败原因、添加失败反馈、排序菜单六项、Home/End、长路径截断 |
| RV-11 | `bcc8bb1` | `service_file_lock_rejects_a_second_scan` 通过：持锁时第二次扫描返回 `AlreadyScanning`，`locks/<watch_id>.lock` 存在，扫描结束后可再次扫描 |

收口门禁 `cargo test --workspace` 全绿（core 116、CLI 16、TUI lib 10、快照 26）。伪终端冒烟中帮助、排序菜单、Home/End、扫描取消后按 `q` 均退出码 0，输出含 `?1049l`/`?2004l`/`?25h`；**说明**：本次只留存了终端文本记录，未生成截图，逐项截图的证据要求尚未满足。

**5-0d 结构与一致性（部分完成，2026-12-05）**

| 评审项 | 提交 | 证据 |
|---|---|---|
| RV-02 根治 | `3b7f777`、`daecbea` | `service_subtree_refresh_keeps_snapshot_invariants` 对 I-1 至 I-4 全量断言；另有错误同步与回退测试；README/spec 已恢复正式说明 |
| RV-16 | `312507f` | `scan_exclude_matches_nested_entries`；ADR-0012 记录语义变化，spec.md 第 5 章同步 |
| RV-22 | `312507f` | `scan_root_depth_is_zero`：全量扫描根深度 0、子目录 1 |
| RV-17 | `2b9f374` | Linux 临时目录实测目录 8 块、稀疏文件 0 块；ADR-0013 决定按 D-08 计入；`scan_directory_inode_overhead_is_optional` 通过 |
| RV-27、RV-32 | `ffa12f5` | `Clock`/`SystemClock`/`FixedClock` 下沉到 `domain::time`；`scan/` 与 `storage/` 内 `crate::service` 引用为 0；扫描结束时间、`record_attempt` 时间与损坏库改名时间戳都经注入时钟取得。两条回归测试修复前失败（实测 `1796458671987283000` vs 注入 `1800000000000000000`），修复后通过；全量测试、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿 |
| RV-26 | `00e592e`、`979cb6c` | 取消令牌统一为 `domain::CancelToken`，删除每次扫描的 5 ms 轮询桥接线程；关闭后入队被拒、队列排空后调度线程退出、执行器 panic 转成失败并清理状态、`reset_cache` 先取消再等到在途扫描结束（最多 5 s）。四条回归测试修复前全部失败（shutdown 后 `enqueue` 为 `Ok`、worker 常驻、panic 后超时无 `Finished` 事件、reset 立即返回），修复后通过；全量测试 core 130、CLI 16、TUI lib 10、快照 26，fmt/clippy 全绿 |
| RV-24 | `58fabc3` | 错误分类由存储层 `Store::error_counts` 用 SQL `GROUP BY kind` 对整份快照统计；25 条错误分两页的测试修复前 `by_kind` 合计 10、Io 类 0，修复后合计 25、Io 类 10 |
| RV-29 | `05495c3` | 启动头检查从 `std::fs::read` 整库改为只读 16 字节；64 MiB 稀疏文件用例的测试进程峰值 RSS 实测 3,309,568 字节（3.2 MiB），评审对照 75.3 MiB 库由 82 MiB 降到 7.2 MiB（本机未重测大库，性能收益沿用评审对照） |
| RV-30 | `aa3fb50` | 同一事务内先把 `watch_state.previous_scan_id` 置空、删除最旧快照，再插入新快照；连续六次提交并强制 checkpoint 后库大小实测修复前 `[270336, 495616, 704512, 733184, 733184, 733184]`、修复后 `[270336, 495616, 507904, 507904, 507904, 507904]`，由约 2.7 份降到 1.88 份，与评审的 76.3→约 50 MiB 比例一致 |
| RV-28 | `aacea29` | 扫描引擎改调 `accounting::classify` 与 `HardLinkSet`，删除内联分类与 `HashSet` 副本；全量测试通过 |
| RV-23 | `ead0fd0`、`532111e`、`604c829` | 执行状态改由协调器 `is_running` 派生，无进度也显示 Running；宽目录每 256 条按 50 ms 节流发进度；慢速后端测试修复前只有 1 次进度，修复后多次。`604c829` 是 `532111e` 的 clippy 补修（管道掩盖了退出码） |
| RV-25 | `ef19868` | 目录读取遇资源耗尽按 10/20 ms 退避重试最多三次，仍失败转 `ScanFatalError::Internal`；两条测试覆盖"一次耗尽后成功"与"持续耗尽失败"；`error_class` 三个决策函数接入调用点 |
| RV-38 | `2276822` | 目录队列改 `pop_back` 深度优先；全量扫描插入前按路径排序让 `dir_stats_path` 索引顺序写。5461 节点深树修复前 BFS/DFS 库大小 3,108,864 / 3,133,440 字节，修复后均为 3,133,440；百万目录的 28% 增量未在大规模上复测，按评审建议先做保险处理 |
| RV-31 | `17a750a`、`b77f845` | 文件日志写入 `logs/dirscope.log`，`--verbose` 开 DEBUG，两条端到端测试；SIGINT 处理器只置原子标志，命令行在安全点检查并以 130 退出，实测退出码 130。TUI 模式不接管 SIGINT，保留 crossterm 按键退出 |
| RV-33 | `1bb55b6` | 阻断错误屏含说明、建议与恢复按键；CLI 启动失败渲染该屏，按 `r` 触发缓存恢复后重新打开；两条 `TestBackend` 渲染测试 |
| RV-35 | `a849653` | 移除 5 处 `dead_code` 例外，core 生产构建告警 0；删 5 个零引用依赖；`MemFs` 按 `test-util` 隔离并导出。评审中 `unicode-width` 零引用的判断有误，实际被 `render.rs` 使用，已恢复 |
| RV-36 | `a22793a`、`6dd15eb`、`6b95b06` | 15 条逐条处理：条目错误带目录内序号、命名错误码常量、去掉 `unreachable!`、规范路径与时间戳损坏归 `Corrupt`、所有写事务改 `BEGIN IMMEDIATE`、订正返回值文档、相对数据目录相对配置文件解析、权限错误不再当不存在、`MemFs` 建子项索引、默认含隐藏文件、CLI help 与 README 补齐、`println!` 改忽略管道中断的安全宏。格式化函数已由 RV-09 接入；文案集中与中文注释只做了 help/README 与 `lib.rs` 的范围，剩余部分留作样式 debt。2026-12-05 的 6-4 已清理这笔 debt：Rust 注释全英文，命令行文案集中到 `cli/src/output/messages.rs`，全量测试与快照不变 |

**5-0d 全部关闭**。收口门禁：全量测试 core 137、CLI 18、TUI lib 12、快照 26、doc-tests 0 全绿，`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`scripts/check-docs.mjs` 全通过；core 生产构建 0 告警。未推送。

**5-0f 跨平台（部分完成，2026-12-05）**

- `ssh <linux-host>` 的 Ubuntu 26.04.1（单核）上完成格式检查、lint、全部测试：core 123、CLI 16、TUI lib 10、快照 26、doc-tests 0，全部通过；脚本走到 `---DONE---`，未跑任何压力基准。
- 工具链与构建产物都在 `$HOME` 下的一次性临时目录，用临时目录内的 `zig cc` 作为 C 编译器；远端 `/tmp` 是 353 MB tmpfs，首次安装因配额失败后已清理并改用 `$HOME`。结束后临时目录与归档均已删除，未安装系统包、未改系统环境。
- Linux 平台实测（目录块、稀疏文件、符号链接）已回填 oq.md 的平台表。
- **未完成**：5-3 的真实目录手工验收；RV-38 等需要基准的项仍只在本机做。

**5-0e 测试与文档（已完成，2026-12-05）**

| 评审项 | 提交 | 证据 |
|---|---|---|
| RV-18（坏测试） | `d6c3197` | `service_enqueue_rejects_duplicate_scan` 改为 `hold(1)` 加 `AlreadyScanning` 断言（原来只 sleep 且无断言）；`remove_keep_data_and_report` 把 `report --depth` 断言移到 remove 前，断言 depth 1 不含第 2 层、depth 2 含第 2 层 |
| RV-18（注入） | `219f684` | `AppService::with_dependencies` 提升到 `test-util`；新增 `test_util::service_with_memfs`；TUI 开发依赖启用该 feature；`cargo test -p dirscope-tui` 26 个快照测试全绿 |
| RV-18（golden） | `219f684` | 12 个 `.snap` 文件与 `tests/snapshot_support/mod.rs`；渲染文本含样式清单，随机 watch id 归一化为 `<watch-id>`。生成后普通模式重跑 26 passed；把 `overview_empty.snap` 临时加一行后该测试 FAILED 且报 `snapshot mismatch`，恢复后通过 |
| RV-18（去真实 I/O） | `219f684` | 快照测试不再扫描 `/tmp`，不再用 `chmod` 造权限错误；`grep` 确认仅剩 `progress` 用例里一个作为标签的 `/tmp/scan` 字符串 |
| RV-18（补测） | `efe229c`、`215172d` | SIGINT 标志与退出码 130、panic hook 保留 unwind、四类启动错误屏、恢复按键映射；TUI lib 从 12 增至 15，CLI 单测 2，全绿；clippy 的可折叠 if 警告在 `215172d` 修复 |
| RV-34 | `825d4b3`、`fb7bc4d`、`4c7c4e2` | 评审第 10 章的 15 篇文档逐篇对齐：测试与门禁命令、状态与证据、设计文档；新增 ADR-0014 记录「路径可访问性不做缓存」；`scripts/check-docs.mjs` 在每次提交前通过（最终 43 个文档、181 个编号） |
| RV-37 | `fb7bc4d` | roadmap.md 第 3 章五条验收标准逐条附证据位置与未勾选原因；phase4 计划 4-8 状态矛盾消除；development/README 清单六项重新核对；workflow.md 新增阶段评审关口 |

收口门禁：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（core 137、CLI 18+2、TUI lib 15、快照 26、doc-tests 0）与 `scripts/check-docs.mjs` 全绿。

**5-0g 业主决策落地（已完成，2026-12-05）**

第 7 章六条已由业主逐条确认，结论写入 oq.md（V-08、OQ-17 至 OQ-21）。

| 条目 | 提交 | 验证 |
|---|---|---|
| OQ-17 失联目录保留数字并打历史值标记 | `fb7a67b` | `missing_watch_keeps_last_snapshot_number_with_historical_label`：删掉监控目录后总览仍显示文件数与 `last snapshot`、`path unavailable`；合计仍排除 |
| OQ-18 局部刷新的合计提示 | `fb7a67b` | `explorer_marks_partial_refresh_totals`：设置 `TOTALS_PARTIAL` 后浏览器头部显示 `includes partial refresh` |
| OQ-19 空目录与无权访问分开 | `fb7a67b` | `explorer_distinguishes_empty_and_inaccessible_children`：分别显示 `empty` 与 `no access` |
| OQ-21 退出超时强制返回 | `eedc3e6` | `shutdown_returns_false_within_timeout_when_worker_is_stuck`：工作线程卡住时 50 ms 超时内返回 false |
| V-08 半冷读数、OQ-20 Linux 终端清单 | `eedc3e6` | 只登记结论，分别在 5-1、5-3 执行 |

三条界面测试做过负向验证：把新文案置空后它们全部 FAILED，恢复后通过。`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（core 138、CLI 18+2、TUI lib 15、快照 29）、`scripts/check-docs.mjs` 全绿。


### 5-1 并发

第一次结论作废，重做后过线并已并入，见 [ADR-0015](../decision/0015-bounded-concurrency.md) 与基准报告第 13.4、13.8 节。

### 5-2 基准与优化

验收时发现第 11 章的"复测"多数没有做，之后补齐，数据在基准报告第 13 章。要点：

| 项 | 结果 |
|---|---|
| 基准脚本 | 重写：每棵树独立的配置与数据目录、跨平台读峰值内存、预热后与 `du` 交替测 3 轮取中位数 |
| RV-30 库体积 | 20 万目录：单份的 2.06 倍；百万目录：2.02 倍，单份比修复前小 13% |
| RV-29 启动内存 | 20 万目录的库上 `list` 7.7 MiB（原 82 MiB）；百万目录的库上 7 MiB（原 680 MiB） |
| RV-38 深度优先 | deep1m 扫描 39.4 至 45.0 s，修复前 65.5 至 69.6 s；遍历顺序不影响内存 |
| RV-39 内存 | 目录节点只占常驻内存的三分之一，其余是条目处理时的临时分配；预留容量没有收益。结论是不重构 |
| 吞吐目标 | 已按 ADR-0016 第 4 项回写 NFR-P-04。串行是 `du` 的 1.03 至 1.23 倍；4 线程约 0.5 至 0.6 倍 |
| 没有做 | design/testing.md 的"典型树"；100 万条目档的并发实验 |

## 4. 评审项与批次的对应

| 评审项 | 级别 | 批次 | 评审项 | 级别 | 批次 |
|---|---|---|---|---|---|
| RV-01 | 阻断 | 5-0a | RV-21 | 中 | 5-0b |
| RV-02 | 阻断 | 5-0a 止血，5-0d 根治 | RV-22 | 中 | 5-0d |
| RV-03 | 阻断 | 5-0a | RV-23 | 中 | 5-0d |
| RV-04 | 阻断 | 5-0a | RV-24 | 中 | 5-0d |
| RV-05 | 阻断 | 5-0a | RV-25 | 中 | 5-0d |
| RV-06 | 高 | 5-0b | RV-26 | 中 | 5-0d |
| RV-07 | 高 | 5-0c | RV-27 | 中 | 5-0d |
| RV-08 | 高 | 5-0c | RV-28 | 中 | 5-0d |
| RV-09 | 高 | 5-0b | RV-29 | 中 | 5-0d |
| RV-10 | 高 | 5-0b | RV-30 | 中 | 5-0d |
| RV-11 | 高 | 5-0c | RV-31 | 中 | 5-0d |
| RV-12 | 高 | 5-0b | RV-32 | 中 | 5-0d |
| RV-13 | 高 | 5-0b | RV-33 | 中 | 5-0d |
| RV-14 | 高 | 5-0b | RV-34 | 中 | 5-0e |
| RV-15 | 高 | 5-0b | RV-35 | 低 | 5-0d |
| RV-16 | 高 | 5-0d，取决于第 3 章第 2 项 | RV-36 | 低 | 5-0d |
| RV-17 | 高 | 5-0f，取决于第 3 章第 3 项 | RV-37 | 低 | 5-0e |
| RV-18 | 高 | 5-0e | RV-38 | 中 | 5-0d |
| RV-19 | 高 | 5-0f | RV-39 | 中 | 5-2 |
| RV-20 | 中 | 5-0b | | | |
