# DirScope 真实目录验收记录

| 项 | 内容 |
|---|---|
| 状态 | macOS 完成；Linux 只完成自动化覆盖的部分，手工验收已取消 |
| 日期 | 2026-12-05 |
| 范围 | roadmap.md 第 3 章第 5 条：macOS 与 Linux 各用一个真实目录，覆盖权限错误、重叠目录、扫描中退出 |

## 1. 结论

**验收结果（2026-12-05）**

| 项 | 平台 | 证据 |
|---|---|---|
| 真实目录全量扫描 | macOS | 本仓库：86062 文件、2618 目录、3.5 GiB、0 错误、1.82 s；`list` 与 `report --depth 1` 输出自洽 |
| 真实目录全量扫描 | Linux | `<linux-host>` 临时小树：扫描成功，`list` 显示文件与目录数一致 |
| 权限错误 | macOS / Linux | 两平台都用 `chmod 000` 的子目录：退出码 3、状态 `incomplete`、`errors: 1`，合计只统计可读部分 |
| 重叠目录 | macOS / Linux | 添加父目录与其子目录后，子目录 JSON `overlap` 含父 watch id、`estimated: true`；合计不重复计入 |
| 失联目录（OQ-17） | macOS | 先前实验的临时树已删除，两行显示 `missing` 与 0 B，合计仍排除 |
| TUI 基本渲染与退出 | Linux | `xterm-256color`、`script -c` 下启动并退出，退出码 0；终端控制序列 1049h/1049l（备用屏幕）、2004h/l（粘贴模式）、25h（光标）齐全 |
| TUI 扫描中退出确认 | macOS | 单元与快照测试覆盖（确认框文案、`q`/`y` 键位、线程停止）；自动化伪终端冒烟退出码 0，但未能稳定复现"扫描进行中"的按键时序，真实手工逐项操作未做 |
| 终端键位 | Linux | 只验证了 `q` 退出与渲染恢复；方向键、`r`/`R`、弹层等在真实终端的逐一手测未做（OQ-20 部分完成） |

两平台的临时目录、测试树与远端编译产物在验收后均已删除，未安装系统包、未改系统环境。

## 2. 没有验证的部分

以下是**未验证**的，不是通过：

- **Linux 上的真实终端手工操作**。只验证了 `xterm-256color` 下启动、基本渲染与 `q` 退出；方向键、`r`/`R`、各弹层没有在真实终端里逐一手测。业主于 2026-12-05 决定取消这项验收，也不再在 `<linux-host>` 上做进一步验证（那台机器是单核，并发在那里没有收益）。oq.md 的 OQ-20 相应关闭为"不再做"。
- **"扫描进行中退出"的真实终端时序**。macOS 上由单元测试、快照测试与伪终端冒烟覆盖，自动化没能稳定复现按键时序，真实手工操作没有做。
- **并发在 Linux 上的收益**。Linux 只跑过格式检查、lint 与全部测试，没有并发基准。
- **按键到画面更新的延迟**（NFR-P-03）。需要真实终端，没有测。
- **三种建议增加的情况**：外置盘断开后的合计、受隐私保护且尚未授权的目录、含大量硬链接的目录。

## 3. 验收中发现并修掉的问题

`scan.jobs = 1` 曾触发"预留键"告警（配置校验只判 `!= 0`），已修并补回归测试。此后 `scan.jobs` 已成为生效的键（ADR-0015）。

## 4. 6-3 清单的自动化补充（2026-12-05）

业主授权：这一轮按自动化与伪终端能覆盖的结果放行，真实终端手工项如实记为未验证，不阻塞收口。证据：[data/2026-12-05-pty-smoke.txt](./data/2026-12-05-pty-smoke.txt)。伪终端用 `xterm-256color`、`100×30`（小窗口项为 `30×8`），在 `dirs200k` 扫描进行中发送按键。`cargo test --workspace` 本轮 214 项通过（core 148、CLI 19、TUI lib 15、快照 30、其它 2）。

| 清单项 | 自动化结果 | 仍未被自动化覆盖 |
|---|---|---|
| 1. 首帧 ≤300 ms（NFR-P-01） | 伪终端从启动到首字节 0.005 至 0.084 s；这是代理读数，不是首帧渲染完成时间 | 真实终端里的首帧体感 |
| 2. 扫描中 `q` → `y` | 通过：确认框出现，退出码 0，备用屏幕/粘贴模式/光标控制序列全部恢复 | 真实终端里的时序与手感 |
| 3. 扫描中 Ctrl-C | 通过：先弹确认框，再按 `y` 退出码 0、终端恢复；只发 Ctrl-C 不确认会停在确认框，符合设计 | 真实终端里的信号时序 |
| 4. 扫描中方向键跟手（NFR-P-03） | 状态层与渲染层测试通过，伪终端连按方向键无异常 | 按键到画面的 P95 延迟 |
| 5. 浏览器键位与帮助/排序/详情/错误列表 | `explorer_navigation_snapshot`、`home_and_end_jump_to_first_and_last_visible_row`、`help_overlay...`、`sort_menu...`、`details_overlay...`、`error_list_overlay...` 通过 | 真实终端逐一手测 |
| 6. `r`/`R` 与“含局部刷新”提示 | `explorer_refresh_uses_subtree_except_at_root`、`explorer_marks_partial_refresh_totals` 通过 | 真实终端里观察头部提示 |
| 7. 小终端不截断、仍能退出 | `small_terminal_degrades` 通过；`30×8` 伪终端退出码 0 且终端恢复 | 真实窗口 resize 中的重绘 |
| 8. 无权目录的错误列表与 `no access` 标记 | `explorer_distinguishes_empty_and_inaccessible_children` 与 CLI 端到端退出码 3 通过；先前真实 `chmod 000` 实验见第 1 章 | 无 |

## 5. 7-1 定时刷新的自动化验收（2026-12-06）

决策见 [ADR-0017](../decision/0017-runtime-refresh.md)：默认每 5 分钟把全部监控目录入队一次全量扫描，相对时间每 30 秒更新一次。原始门禁输出：[data/2026-12-06-runtime-refresh-gates.txt](./data/2026-12-06-runtime-refresh-gates.txt)。

| 项 | 自动化结果 | 证据 |
|---|---|---|
| 配置默认值与校验 | 通过 | `app_config_defaults_match_spec` 断言默认 `5m` 等于 300 秒；`app_config_accepts_refresh_duration_and_rejects_invalid` 断言 `1h30m` 等于 5400 秒，`daily` 报 `refresh.schedule` 配置错误 |
| 定时扫描入队与收口 | 通过 | `refresh_timer_enqueues_and_stops_on_shutdown` 以 40 ms 间隔验证队列至少两次入队，`shutdown` 后 100 ms 内队列数量不再增长 |
| 相对时间刷新 | 通过 | `relative_time_refreshes_every_thirty_ticks`：前 29 个 Tick 不标记 dirty，第 30 个 Tick 更新时间并标记 dirty |
| 全量门禁 | 通过 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 217 项通过、`node scripts/check-docs.mjs` 校验 48 个文档与 188 个编号 |

未覆盖：长时间运行下的调度漂移、休眠唤醒后的首次到期时刻、真实终端里观察第 30 秒的重绘；CLI 的一次性命令不启动调度线程（ADR-0017 的设计）。

## 6. 7-2 面包屑导航的自动化验收（2026-12-06）

决策见 [ADR-0018](../decision/0018-breadcrumb-navigation.md)：按 `b` 在浏览器标题行选择从监控根到当前目录的任意一级，不新增布局行。原始门禁输出：[data/2026-12-06-breadcrumb-gates.txt](./data/2026-12-06-breadcrumb-gates.txt)。

| 项 | 自动化结果 | 证据 |
|---|---|---|
| 路径层级 | 通过 | `explorer_ancestor_paths_cover_root_and_each_level` 断言空路径、`a`、`a/b` 分别得到 1、2、3 级 |
| 选择与跳转 | 通过 | `explorer_breadcrumb_snapshot_and_jump` 从 `a/b` 按 `b` 选中当前级，两次 `h` 回到根，Enter 后路径为空且选择态清空 |
| 渲染 | 通过 | [explorer_breadcrumb.snap](../../crates/tui/tests/snapshots/explorer_breadcrumb.snap) 首行为 `/w / a / [b]`；[explorer_navigation.snap](../../crates/tui/tests/snapshots/explorer_navigation.snap) 帮助行为 `? help  q overview  b crumb  c cancel` |
| 全量门禁 | 通过 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 219 项通过、`node scripts/check-docs.mjs` 校验 49 个文档与 188 个编号 |

未覆盖：窄终端下极长路径的选中级被截断后的定位；真实终端里 `b`、`h/l`、Enter 的手感与按键延迟。

## 7. 7-3 受保护路径授权提示的自动化验收（2026-12-06）

决策见 [ADR-0019](../decision/0019-protected-path-hint.md)：macOS 上 `~/Desktop`、`~/Documents`、`~/Downloads`、`~/Library/Mail` 或其子路径的权限错误追加授权提示。原始门禁输出：[data/2026-12-06-protected-path-hint-gates.txt](./data/2026-12-06-protected-path-hint-gates.txt)。

| 项 | 自动化结果 | 证据 |
|---|---|---|
| core 判定 | 通过 | `privacy_hint_matches_known_macos_paths` 在 macOS 对 `Desktop` 子路径与 `Library/Mail` 返回真，对 `DesktopBackup` 与非权限错误返回假；非 macOS 全部为假 |
| TUI 条目错误 | 通过 | `error_list_shows_protected_path_hint` 用 MemFs 在 `~/Documents/protected/blocked` 制造权限错误，错误列表出现 `grant access in System Settings` |
| TUI 扫描根失败 | 通过 | `protected_root_failure_notice_shows_hint` 对 `~/Desktop/protected` 的 `Operation not permitted` 失败追加提示；`finished_error_is_rendered_with_reason` 确认非受保护路径不追加 |
| 全量门禁 | 通过 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 222 项通过、`node scripts/check-docs.mjs` 校验 50 个文档与 188 个编号 |

未覆盖：真实 TCC 未授权目录的端到端扫描、外置卷、清单外的受保护位置；CLI 的提示复用同一 core 判定与既有 `reason` 字段，但没有真实 TCC 场景的端到端用例。

## 8. 7-4 Top-N 大文件的自动化验收（2026-12-06）

决策见 [ADR-0020](../decision/0020-top-n-files.md)：每目录只保留有界 Top-N，默认 10，`[top_files] count` 允许 `0..=100`（0 关闭）；按 allocated size 降序、同大小按 name 升序，并记录 logical size；Top-N 去重独立于计量合计，按目录 path 字典序执行以保证并行与串行结果相同。Schema 升到 v2 并新增 `top_files` 表；`top_files.count` 不进入 config digest。原始门禁输出：[data/2026-12-06-top-n-gates.txt][top-n-gates]。

| 项 | 自动化结果 | 证据 |
|---|---|---|
| 扫描保留与排序 | 通过 | `scan_top_files_are_bounded_sorted_and_per_directory` 断言每目录候选有界、按 allocated size 与 name 排序，并同时保留 logical size；目录与符号链接不进入候选 |
| 硬链接去重与确定性 | 通过 | `scan_top_files_dedupe_hardlinks_independently` 断言 Top-N 与计量合计使用独立 inode 集合；`scan_top_files_parallel_matches_serial_with_cross_directory_hardlinks` 断言跨目录别名按目录 path 字典序处理后并行与串行结果相同 |
| 持久化、迁移与子树刷新 | 通过 | `storage_roundtrip` 与 `storage_subtree_refresh_recomputes_ancestors` 覆盖候选写入和子树替换；`storage_migrates_v1_to_v2` 断言旧库升级后 `user_version` 为 2 且存在 `top_files` |
| 配置与服务 | 通过 | `app_config_rejects_invalid_top_files_count` 断言 `0` 与 `101` 报 `top_files.count` 错误；`config_digest_ignores_jobs_and_tracks_scan_behavior` 断言数量变化不改摘要；`service_explorer_and_top_files_use_configured_count` 断言浏览器和 `top_files` 查询使用配置数量 |
| CLI | 通过 | `report_top_json_and_text` 断言 `report --top 2 --json` 输出 `top_files`，每项含 `name`、`allocated_size`、`logical_size`，文本含 `allocated:` 与 `logical:`；未传 `--top` 的省略行为由 JSON 结构与文本分支保证，未单独做端到端断言 |
| TUI | 通过 | `details_overlay_snapshot` 显示 `top files: watch root` 与排序后的文件行；[details_overlay.snap](../../crates/tui/tests/snapshots/details_overlay.snap) 已同步；`details_overlay_uses_explorer_path_for_top_files` 断言浏览器传当前 path |
| 全量门禁 | 通过 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 231 项通过（CLI 20、core 158、TUI lib 17、TUI 快照 34、CLI bin 2、doc-tests 0）、`node scripts/check-docs.mjs` 输出 `文档校验通过（51 个文档，188 个已定义的编号）` |

未覆盖：真实终端里详情弹层 Top-N 的逐一手感与窄行截断；`top_files.count = 100` 的大目录内存基准；CLI 未传 `--top` 时省略字段的单独负向断言；真实 TCC 未授权目录与外置卷上的 Top-N 展示。这些不改变已确认的自动化验收结果。

## 9. 7-5 历史快照与趋势的自动化验收（2026-12-06）

决策见 [ADR-0021](../decision/0021-history-snapshots-and-trend.md)：`history.retain` 生效，默认 5、允许 `2..=20`；`enabled` 仍只接受 `true` 并告警忽略。全量提交先删旧再插新，保持页复用；`watch_state.current/previous` 仍只服务主列表 delta。TUI 详情弹层追加文本趋势与首尾差值，按 `display.size_basis` 选口径，打开时取一次数据，扫描中不刷新；主列表与 CLI 不变。原始门禁输出：[data/2026-12-06-history-trend-gates.txt][history-trend-gates]。

| 项 | 自动化结果 | 证据 |
|---|---|---|
| 配置 | 通过 | `app_config_defaults_match_spec` 断言 `retain = 5`；`app_config_accepts_valid_history_retain` 覆盖 2、5、20 无告警；`app_config_rejects_history_retain_outside_range` 断言 1 与 21 报 `history.retain`；`app_config_warns_and_ignores_disabled_history` 断言 `enabled = false` 只告警且保留份数仍为 5 |
| 保留与页复用 | 通过 | `storage_snapshot_retention_keeps_last_five_and_history_is_newest_first` 连续提交七次后 `snapshot_history` 只剩最新五份且按新→旧排列，前两份 id 的 `top_files` 已被级联删除；`storage_commit_keeps_database_at_five_snapshots` 在十二次提交后比较第 7 与第 12 次的库文件，断言稳态不线性增长 |
| 历史读取与迁移 | 通过 | 同一测试断言 `limit = 3` 只返回三份；`storage_migrates_v1_to_v2` 追加断言 v1→v2 迁移带上 `scans_watch_id_scan_id` 索引，schema 版本仍为 2 |
| 服务 | 通过 | `service_watch_details_exposes_retained_history_newest_first` 断言 `watch_details().history` 长度为 5、顺序为提交顺序的倒序，`current/previous` 仍是最后两次；历史首尾 `config_digest` 不同可供界面占位 |
| TUI 趋势 | 通过 | `details_overlay_shows_sparkline_and_size_basis_change` 断言 allocated 口径 `▁▃▅█`、`change: +300 B` 与 logical 口径 `▁█▃▅`、`change: +60 B`；`details_overlay_trend_placeholders_for_short_or_incomparable_history` 覆盖空/单份的 `trend: -`、`change: new` 与摘要不一致的 `change: -`；`details_overlay_keeps_the_snapshot_taken_when_it_opened` 断言二次扫描与扫描事件后仍显示打开时的快照 |
| 黄金快照 | 通过 | `details_overlay_snapshot` 已用 `UPDATE_SNAPSHOTS=1 cargo test -p dirscope-tui --test snapshots` 更新，新增 `trend: -  change: new` 行：[details_overlay.snap](../../crates/tui/tests/snapshots/details_overlay.snap) |
| 全量门禁 | 通过 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 238 项通过（CLI 20、core 162、TUI lib 17、TUI 快照 37、CLI bin 2、doc-tests 0）、`node scripts/check-docs.mjs` 输出 `文档校验通过（52 个文档，188 个已定义的编号）` |

未覆盖：真实终端里窄行趋势的截断手感；`retain = 20` 的大目录磁盘基准；摘要不一致的 TUI 场景由构造的 `WatchDetails` 覆盖，未做"改配置再扫真实目录"的端到端演练；CLI 未新增趋势字段，按 ADR-0021 不做端到端负向断言；扫描中不刷新按事件层断言，未做真实终端的逐一手测。这些不改变已确认的自动化验收结果。

## 10. 7-6 跟随符号链接（含环检测）的自动化验收（2026-12-06）

决策见 [ADR-0022](../decision/0022-symlink-following.md)：默认关闭，`scan.follow_symlinks = true` 开启跟随；扫描层按 `(dev, ino)` 祖先栈检测环，仍遵守 `same_filesystem`，悬空与解析错误只记为条目错误。原始门禁输出：[data/2026-12-06-symlink-following-gates.txt][symlink-following-gates]。

| 项 | 自动化结果 | 证据 |
|---|---|---|
| 配置与摘要 | 通过 | `app_config_defaults_match_spec` 断言默认 `false`；`app_config_accepts_follow_symlinks_both_ways` 断言 `true`/`false` 均合法且无告警；`scan_policy_carries_follow_symlinks` 覆盖 `ScanPolicy` 字段；`config_digest_ignores_jobs_and_tracks_scan_behavior` 追加断言跟随开关翻转摘要 |
| fs 解析能力 | 通过 | `real_fs_stat_follows_file_and_directory_targets` 覆盖文件/目录目标、悬空与循环错误；`mem_fs_stat_follow_resolves_relative_chain` 覆盖相对链式解析；`mem_fs_stat_follow_reports_dangling_and_loop` 覆盖受控错误 |
| 环检测与兄弟别名 | 通过 | `scan_self_symlink_loop_is_skipped`、`scan_parent_child_symlink_loop_is_skipped` 断言祖先环只计链接；`scan_sibling_symlinks_to_same_directory_are_not_loops` 断言兄弟链接指向同一目录不误判 |
| 体积口径与后代 | 通过 | `scan_follow_symlink_to_file_counts_bytes_without_top_file` 断言目标字节计入当前目录且不进 Top-N；`scan_follow_symlink_to_directory_creates_descendants` 断言链接路径下生成子树；`scan_follow_symlink_cross_filesystem_is_skipped` 断言目标设备跨边界时标记 `MOUNT_SKIPPED` |
| 并发一致性 | 通过 | `scan_following_parallel_matches_serial` 在 2、4、8 线程下与串行规范化结果相同 |
| 全量门禁 | 通过 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 250 项通过（CLI 20、core 174、TUI lib 17、TUI 快照 37、CLI bin 2、doc-tests 0）、`node scripts/check-docs.mjs` 输出 `文档校验通过（53 个文档，188 个已定义的编号）` |

未覆盖：跨 watch 的别名重复计量（重叠检测基于添加时的 canonical 路径）；开启跟前后改配置再扫真实目录的端到端演练；跟随开启下的性能基准与真实终端手感。摘要翻转由配置测试覆盖，默认关闭语义由 `scan_follow_symlinks_defaults_to_off` 覆盖。

## 11. 第二段完成后的归档门禁（2026-12-06）

7-1 至 7-6 均已完成并归档到 ADR-0017 至 ADR-0022、roadmap.md 第 2 章与本记录第 5 至 10 章。按临时计划自身的约定，那份临时计划在全部完成后删除；本节的门禁在该删除之后运行，因此文档数比第 10 章少 1。最终原始输出：[data/2026-12-06-final-gates.txt][final-gates]。

| 项 | 自动化结果 | 证据 |
|---|---|---|
| 全量门禁 | 通过 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 250 项通过（CLI 20、core 174、TUI lib 17、TUI 快照 37、CLI bin 2、doc-tests 0）、`node scripts/check-docs.mjs` 校验 52 个文档与 188 个编号 |
| 工作区 | 干净 | 临时计划删除与本节文档更新单独提交，不推送 |

仍未验证：macOS 真实终端的首帧体感、按键延迟与逐一手测；Linux 手工验收（业主已取消）；真实 TCC 未授权目录、外置卷与跟随开启下的性能基准。

## 12. v0.2 收口验证补记（2026-12-06）

### 12.1 CI 配置与本地复核

`.github/workflows/ci.yml` 初版矩阵为 `macos-latest` 与 `ubuntu-latest`，步骤 fmt、clippy、test、check-docs；2026-12-06 按业主决定收敛为仅 `ubuntu-latest`，并移除矩阵。不缓存、不发布产物、不交叉编译。YAML 结构与触发条件已本地解析校验；触发方式见本节下文。

本地在 macOS 上复跑同样的四项门禁全部通过：250 项测试、54 个文档、188 个编号，原始输出见 [data/2026-12-06-v020-gates.txt][v020-gates]。

Linux 上首次运行 7-1 至 7-6 之后测试的结果：**已验证**。workflow 已随 v0.2.1 推送到远端。首轮手动 dispatch（run `47618677537`）在 Ubuntu 的 `cargo test` 上暴露硬链接用例的 4 KiB 差额：测试把监控根目录自身的 `st_blocks` 算进了 `du`，而 DirScope 按 ADR-0013 把它计入未扫描的父目录。修正测试比较口径（commit `fe76435`）后，第二轮手动 dispatch（run `47619352045`）在 `macos-latest` 与 `ubuntu-latest` 上四项门禁全部通过。这是当时的双平台历史结果；当前 CI 仅保留 Ubuntu。

触发方式保持仅 `workflow_dispatch`，普通 push 与 PR 不消耗 CI 额度；action 与 Node 版本以 `.github/workflows/ci.yml` 为准。四项门禁不变，CI 平台已收敛为仅 `ubuntu-latest`。Linux 的手工验收仍按业主决定取消；这里验证的是远端自动化门禁，不等于人工手测。

### 12.2 自动化补缺（2026-12-06）

两项新用例已加入 `crates/cli/tests/cli.rs`，走真实二进制与 RealFs：

| 用例 | 结果 | 证据 |
|---|---|---|
| 含大量硬链接的目录 | 通过 | `scan_many_hardlinks_counts_once_and_matches_du`：1 个 64 KiB 文件加 64 个硬链接，扫描后的分配大小只计一次，与 `/usr/bin/du -sk` 的换算值一致：macOS 上逐字节相同；Linux 上按 ADR-0013 扣除监控根目录自身的 4096 字节（该块计入未扫描的父目录） |
| 目录失联后的合计 | 通过 | `detached_volume_watch_is_missing_excluded_and_recovers`：用 `hdiutil` 建 10 MiB 镜像、挂载、扫描、断开并移除挂载点；行显示 `missing`、合计排除该 watch，重新挂载后可再扫描 |

实测确认了一个口径：失联的 watch 行保留上次快照的 `allocated_size`，被排除的是合计，与"显示失联、合计排除"的要求一致。

全量门禁 252 项通过，原始输出见 [data/2026-12-06-acceptance-gaps-gates.txt][acceptance-gaps-gates]。

### 12.3 待业主手测的清单（约 30 分钟）

以下项目在自动化里无法可靠复现，留空由业主填写。观察结果未填的项保持"未验证"，不声称通过。

| 项 | 操作 | 预期 | 观察结果 | 结论 |
|---|---|---|---|---|
| H-1 扫描中 `q`/`y` 退出 | 对大目录启动扫描，扫描进行中按 `q`，再按 `y` | 进程退出，终端恢复正常，提示符可见、无残留控制序列 | 扫描中按 `q` 再按 `y` 可退出，终端恢复正常；业主其后确认退出码已验证 | 通过（业主确认） |
| H-2 扫描中 Ctrl-C/`y` 退出 | 对大目录启动扫描，扫描进行中按 Ctrl-C，再按 `y` | 退出码 130，终端恢复正常 | 扫描中按 Ctrl-C 再按 `y` 可退出，终端恢复正常；业主其后确认退出码已验证 | 通过（业主确认） |
| H-3 首帧体感（NFR-P-01） | 有缓存时启动 `dirscope` 到总览出现 | 体感快速；请记录大致秒数 | 修复前白屏需键盘激活；修复后业主在真实终端确认不按键即出现总览、首帧迅速 | 通过：修复后复测，见 §12.5 |
| H-4 按键延迟（NFR-P-03） | 后台扫描期间按方向键与 `Enter` | 画面及时更新；请记录体感延迟 | 按键延迟可接受 | 通过 |
| H-5 TCC 未授权提示 | 对未授权的 `~/Documents` 等目录添加并扫描 | TUI 与 CLI 给出去系统设置授权的提示 | 2026-12-06 用本机真实被 TCC 拒绝的 `~/Downloads` 与 `~/Library/Mail` 验证：CLI 的 `reason`（文本与 JSON）含完整提示、退出码 3；TUI notice 显示提示（100 列下截为 `grant access…`），见 §12.7 | 通过（真实 TCC 未授权） |
| H-6 实体外置盘断开（可选） | 添加外置盘目录并扫描，拔盘后查看 | 行显示失联、合计排除，插回后可重扫；磁盘镜像用例已覆盖同类逻辑 | 2026-12-06 在真实 USB ExFAT 盘上卸载/挂回：两行均显示 `missing`、`aggregate: null`；挂回重扫后恢复 `ok` 与合计，见 §12.6 | 通过（真实外置盘） |

### 12.4 业主手测回执（2026-12-06）

业主已在真实终端完成上述实测。两项退出操作均确认可退出且终端恢复正常，但**未观察到退出码**，退出码契约仍只由自动化测试覆盖，手测部分保持未验证。按键延迟可接受。

**新发现的问题**：启动时出现白屏，需要键盘激活才能进入 UI。这使 NFR-P-01（首帧体感）在本轮手测中未通过；`dirscope list` 约 0.5 s 只是 CLI 旁证，不能代替 TUI 首帧结果。该问题未在本轮修改，待排期排查；后续修复与业主复测结论见 §12.5，H-3 已判定通过。

TCC 未授权与实体外置盘断开两项未验证：实测中几乎所有目录均可添加扫描，没有遇到受保护目录；外置盘未测试。自动化侧已有磁盘镜像的失联用例覆盖同类逻辑，但不声称覆盖真实 TCC 或真实外置盘。

### 12.5 首帧白屏的修复与待复测（2026-12-06）

H-3 记录的启动白屏已定位到 `crates/tui/src/lib.rs` 的事件循环：它原来在 `rx.recv()` 阻塞之后才检查 `app.dirty` 画帧，而 `App::new` 虽把 `dirty` 置为 `true`，在第一个按键或第 30 次 Tick 之前没有任何事件，因此首帧一直不画。现改为进入阻塞前先画一帧。

证据：新增用例 `tests::first_frame_is_drawn_before_any_event` 用 TestBackend 提供一条没有事件的通道。修复前缓冲区全空、断言失败；修复后首帧含 `DirScope`、断言通过。TUI 全量测试 18 项单元测试加 37 项快照测试通过。

业主随后在真实终端复测：启动 `dirscope` 后不按任何键即出现总览，首帧迅速。据此 H-3 / NFR-P-01 判定通过，§12.3 的结论已回填，相关债务也从清单移除。

同日的首帧延迟优化也记在这里：`PRAGMA quick_check` 对 412 MiB 缓存实测 503 ms，按 [ADR-0023](../decision/0023-deferred-integrity-check.md) 改为 TUI 首帧后在后台执行，CLI 仍同步检查。PTY 实测有缓存时首帧约 5 ms；这只是代理读数，真实终端的通过结论来自业主复测。

### 12.6 实体外置盘断开（H-6）复验（2026-12-06）

真实 USB ExFAT 盘 `/Volumes/USB_DISK`（`diskNs1`）挂载后，用隔离数据目录添加并扫描盘上两个目录，其中 `System Volume Information` 含 2 个文件，基线合计 512.0 KiB / 88 B / 2 files / 2 dirs。`diskutil unmount` 让挂载点消失后，`dirscope list` 与 `status` 的两行均为 `state=missing`、`missing=true`，JSON 的 `aggregate` 变成 `null`（失联项不计入合计）；`dirscope check` 仍为 `cache ok`。`diskutil mount diskNs1` 挂回后，路径一恢复即不再显示失联（读取时判定），主动 `scan --all` 后扫描时间更新、合计回到基线值。原始输出见[data/2026-12-06-external-disk-h6.txt][external-disk-h6]。

本项验证的是 CLI 的 `list`/`status` 视图（与 TUI 总览共用总览数据），TUI 画面未单独截图。文本 `list` 对 `/Volumes/USB_DISK/System Volume Information` 的左截断在挂回后仍存在，与失联判定无关。

### 12.7 真实 TCC 未授权（H-5）验证（2026-12-06）

本机当前进程对 `~/Downloads` 与 `~/Library/Mail` 的 `ls`/`find` 均返回 `Operation not permitted`，两者都在 [ADR-0019](../decision/0019-protected-path-hint.md) 的已知清单内。用隔离数据目录添加这两个路径后 `scan --all` 得到 2 项 `failed`、退出码 3；文本与 JSON 的 `reason` 均为 `root directory is not accessible: Operation not permitted (os error 1); grant access in System Settings > Privacy & Security`，JSON 为 `ok=false`、`error.code=partial_failure`；`list` 显示 `never` 且 `aggregate: null`。

TUI 在 PTY（`xterm-256color`、100×30）中按 `r` 刷新选中项后，notice 显示 `scan failed: root directory is not accessible: ... — grant access…`；100 列下提示被截断，完整文案由 `protected_root_failure_notice_shows_hint` 在 TestBackend 上断言。按 `e` 的错误列表为 `No scan errors recorded.`：根目录失败不产生条目错误（ADR-0019 §2 第 5 条），提示走 notice。原始输出见[data/2026-12-06-tcc-denied-h5.txt][tcc-denied-h5]。

退出码（H-1、H-2）的逐一手测由业主其后确认已验证，§12.3 对应两行已回填；至此 TD-04 三项契约均有证据，债务关闭。

[top-n-gates]: ./data/2026-12-06-top-n-gates.txt
[history-trend-gates]: ./data/2026-12-06-history-trend-gates.txt
[symlink-following-gates]: ./data/2026-12-06-symlink-following-gates.txt
[final-gates]: ./data/2026-12-06-final-gates.txt
[v020-gates]: ./data/2026-12-06-v020-gates.txt
[acceptance-gaps-gates]: ./data/2026-12-06-acceptance-gaps-gates.txt
[external-disk-h6]: ./data/2026-12-06-external-disk-h6.txt
[tcc-denied-h5]: ./data/2026-12-06-tcc-denied-h5.txt
