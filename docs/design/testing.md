# 详细设计：测试与基准

| 项 | 内容 |
|---|---|
| 对应需求 | NFR-T-01、NFR-T-02 |
| 关联规格 | spec.md 第 9 章（要测哪些场景是这里的硬性输入） |
| 位置 | 各模块内的 `#[cfg(test)] mod tests`、各 crate 的 `tests/`；基准在 5-2 引入 |

## 1. 分层

| 层 | 测什么 | 位置 | 手段 |
|---|---|---|---|
| 单元测试 | 纯逻辑：计量、配置解析、路径规范化、格式化 | 各模块内的测试 | 内置测试框架 |
| 组件测试 | 扫描引擎的遍历、取消、错误、排除、并发终止 | `crates/core/src/scan/tests.rs` | 内存文件系统 `MemFs` |
| 集成测试 | 平台相关行为：符号链接、硬链接、稀疏文件、权限 | `crates/core/src/fs/tests.rs` | 临时目录 |
| 持久化测试 | 事务、保留策略、子树刷新、恢复 | `crates/core/src/storage/tests.rs` | 临时目录里的 SQLite |
| 服务层测试 | 用例的端到端 | `crates/core/src/service/tests.rs` | `MemFs` 加临时目录里的 SQLite |
| 界面快照 | 各视图与弹层的渲染结果 | `crates/tui/tests/snapshots.rs` | `TestBackend`、`MemFs` 加固定时钟 |
| 命令行端到端 | 真实二进制的命令、退出码、JSON 结构 | `crates/cli/tests/cli.rs` | `std::process::Command` |
| 性能基准 | 扫描吞吐、聚合耗时、提交耗时、峰值内存 | 5-2 决定的位置 | 见第 9 章 |

全部测试只使用临时目录与生成的文件，不触碰真实的用户数据。

`fs` 与 `scan` 是 core 的私有模块，不能被 `tests/` 下的独立集成测试 crate 访问，
因此它们的测试放在各自模块内的 `#[cfg(test)] mod tests` 中。这样
`cargo test --workspace` 默认就能覆盖，且不破坏"core 只公开 domain 与 service"的边界。

## 2. 内存文件系统（测试替身）

`MemFs` 位于 core 的 fs 模块，通过 `test-util` feature 从 `dirscope_core::test_util` 导出，供 core、tui 的测试使用。展示层测试用 `service_with_memfs(dir, fs, config_text)` 注入内存文件系统与固定时钟，数据库仍落在 `dir` 的真实临时目录里。

```rust
let fs = MemFs::builder()
    .file("/w/a/f.txt", 1000)
    .dir("/w/a/b")
    .symlink("/w/a/link", "/w/a/b")
    .hardlink("/w/a/h1", "/w/a/h2", 500)     // 同一个 inode，nlink 为 2
    .sparse("/w/a/big", 1 << 30, 4096)        // 逻辑大小 1 GiB，只占一块
    .denied("/w/a/secret")                    // read_dir 返回 PermissionDenied
    .mount("/w/a/mnt", DeviceId(2))           // 不同的设备号
    .build();
```

- `blocks` 默认由文件大小按 4096 字节向上取整，可以显式指定。
- 故障注入：`fail_after(n)` 让第 n 次读目录失败；`remove_before_scan(path)` 模拟扫描开始前目录消失。
- 配合取消测试：`hold(n)` 让第 n 次读目录阻塞，直到测试放行。

## 3. 真实文件系统测试

辅助函数放在 `tests/common/mod.rs`：

| 函数 | 作用 |
|---|---|
| `tree(depth, fanout, files_per_dir, file_size)` | 生成确定性的目录树，返回临时目录 |
| `make_hardlink(a, b)` | 创建硬链接 |
| `make_symlink(target, link)` | 创建符号链接 |
| `make_sparse(path, size)` | 创建稀疏文件 |
| `deny_read(dir)` | 去掉目录的读权限 |

规则：

- 以 root 运行时跳过权限测试，并输出跳过的原因。
- 断言分配大小时只检查非负与块对齐，不断言具体数值，因为数值因平台与文件系统而异。
- 比较路径时使用规范化之后的结果。macOS 上 `/tmp` 是指向 `/private/tmp` 的符号链接。
- 测试的前提在某平台不成立时跳过并标记原因，不静默通过。

## 4. 需求到测试的映射

对应 spec.md 第 9 章的场景清单：

| 场景 | 测试 | 位置 |
|---|---|---|
| 目录遍历 | `scan_traverse_counts_files_and_dirs`、`real_fs_walk_reads_temp_dir` | core |
| 存储计算 | `accounting_totals_empty_dir`、`accounting_totals_with_children`、`real_fs_sparse_reports_smaller_blocks` | core |
| 嵌套目录聚合 | `aggregate_identity_on_hand_built_tree`、`aggregate_matches_naive_on_64_random_trees` | core |
| 空目录 | `scan_empty_dir_has_only_root` | core |
| 隐藏文件 | `scan_hidden_included_and_excluded` | core |
| 符号链接 | `real_fs_symlinks_are_not_followed`、`real_fs_stat_follows_file_and_directory_targets`、`mem_fs_stat_follow_resolves_relative_chain`、`mem_fs_stat_follow_reports_dangling_and_loop`、`scan_self_symlink_loop_is_skipped`、`scan_parent_child_symlink_loop_is_skipped`、`scan_sibling_symlinks_to_same_directory_are_not_loops`、`scan_follow_symlink_to_file_counts_bytes_without_top_file`、`scan_follow_symlink_to_directory_creates_descendants`、`scan_follow_symlink_cross_filesystem_is_skipped`、`scan_following_parallel_matches_serial` | core |
| 硬链接 | `scan_hardlink_dedupe_counts_once`、`real_fs_hardlink_shares_inode` | core |
| 稀疏文件 | `scan_sparse_file_uses_allocated_blocks`、`real_fs_sparse_reports_smaller_blocks` | core |
| 权限错误 | `scan_permission_denied_marks_inaccessible`、`real_fs_permission_skips_when_root` | core |
| 排除规则 | `scan_exclude_dir_prunes_and_file_skips`、`exclude_matching_is_case_sensitive_when_requested` | core |
| 缓存一致性 | `storage_atomicity_on_failed_batch`、`storage_persists_across_reopen` | core |
| 重叠监控目录 | `overview_overlap_ancestor_covered`、`overview_ancestor_without_snapshot_does_not_cover` | core |
| 中断的扫描 | `scan_cancel_before_start_returns_cancelled`、`scan_cancel_mid_dir` | core |
| 持久化与恢复 | `storage_roundtrip`、`storage_schema_too_new_is_rejected`、`storage_corrupt_database_is_detected`、`storage_reconcile`、`recover_cache_renames_corrupt_database` | core、cli |
| 快照对比 | `overview_delta`、`delta_unavailable_when_config_changed` | core |
| 子树刷新 | `storage_subtree_refresh_recomputes_ancestors`、`storage_subtree_refresh_without_snapshot_is_not_found` | core |
| 配置与清单 | `watchlist_*`、`app_config_*`、`config_digest_*`、`format_*` | core |
| 应用服务 | `service_*`（10 个用例） | core |
| TUI | `overview_empty_state_snapshot`、`overview_with_watch_snapshot`、`small_terminal_degrades`、六个弹层快照、`explorer_navigation_snapshot` | tui |
| CLI | `add_and_list_json`、`duplicate_add_exits_partial`、`scan_all_commits_and_status`、`remove_keep_data_and_report` 等 18 个 | cli |
| 大目录树性能 | 5-2 的基准脚本与基准报告；MVP 不包含性能结论 | Phase 5 |

未覆盖的场景与原因：

- 跟随开启时跨监控目录的别名重复计量：重叠检测基于添加时的 canonical 路径，两个不同路径的别名不会自动合并；这是 ADR-0022 的已知边界。
- 跟随开启改变体积口径的前后快照对比仍由 config digest 阻止；没有做"改配置后真实目录重扫"的端到端演练，摘要翻转由配置测试覆盖。
- `storage_read_during_write`：WAL 隔离由 SQLite 保证，4-6 的事务测试验证了提交失败时旧快照完整。
- schema 迁移链：`MIGRATIONS` 为空，只有 v1；`schema_too_new` 与损坏检测已覆盖，`CannotMigrate` 在无历史版本时不可达。
- 性能基准与峰值内存：按计划属于 Phase 5。

`cargo test --workspace` 默认覆盖全部上述测试；平台不支持的用例跳过并输出原因。

## 5. 属性测试

`crates/core/src/accounting/tests.rs` 用固定种子的线性同余法生成随机树，直接构造 `DirNode` 列表（不经过 `MemFs`）。深度、扇出、文件大小由种子决定。

对每棵树断言：

1. 每个节点都满足不变量 I-1。
2. 聚合结果与朴素递归的参考实现逐字段一致。

种子覆盖 64 棵树，失败时报出种子，方便复现。`jobs = 1` 与 `jobs = 4` 的扫描对拍属于 5-1 的有界并发，那时候才补。

## 6. 持久化测试要点

| 测试 | 断言 |
|---|---|
| 提交原子性 | 在批量插入中途制造失败，旧快照仍然完整可读 |
| 保留策略 | 连续提交七次后只剩最新五份（`retain = 5`），按新→旧排列，旧 id 的明细已级联删除；库文件在稳态不随提交线性增长（ADR-0021） |
| 子树刷新 | 子树的行被替换；祖先的合计正确；祖先带 `TOTALS_PARTIAL`；`dir_id` 不冲突 |
| 版本过新 | `user_version` 大于程序认识的最大版本时返回 `SchemaTooNew`，数据不动 |
| 文件损坏 | 数据库文件写入垃圾字节后返回 `Corrupt` |
| 对账 | 清单里没有的监控目录的扫描被删除；清单不可用时不删除 |
| 读写并发 | 写事务进行期间，读连接始终读到一份完整的快照 |

## 7. 界面快照测试

```rust
fn snapshot(name: &str, size: (u16, u16), script: &[Action])
```

- 用 `TestBackend::new(size)` 创建终端，驱动 `App` 走完脚本，`tests/snapshot_support/mod.rs` 把缓冲区序列化成逐行文本加非默认样式清单，与 `tests/snapshots/<name>.snap` 比对。
- 更新快照：`UPDATE_SNAPSHOTS=1 cargo test -p dirscope-tui`，然后在评审里逐个看差异。
- 时间用固定时钟，数据用 `MemFs` 加临时目录里的 SQLite；快照里的随机 watch id 归一化为 `<watch-id>`，所以结果可重复。
- 当前覆盖 12 张：空总览、含重叠与估算的总览、小终端、六个弹层（帮助、添加、排序、错误列表、详情、退出确认）、阻断错误屏、浏览器导航、排序菜单生效后。扫描中、路径不可访问、浏览器空目录、局部刷新标记、空/无权区分等场景由断言覆盖（共 29 个测试），golden 文件在 5-2 按需要补。

## 8. 命令行端到端

- 用 `env!("CARGO_BIN_EXE_dirscope")` 启动真实的二进制，`--config` 与 `--data-dir` 指向临时目录。
- 断言退出码、标准输出的 JSON 结构（解析后检查字段）、标准错误的提示。
- 覆盖：没有子命令而标准输出不是终端时退出码 2；重复添加退出码 2；扫描含不可访问目录时退出码 3；`list --json` 带 `schema_version`；`report --depth` 的层级正确。

## 9. 性能基准

工作负载（由 `scripts/bench/gen.mjs` 生成，性能树的文件是空文件；前四棵是默认生成的）：

| 名称 | 形态 | 条目数 |
|---|---|---|
| wide100k | 一个目录下 10 万个文件 | 100001 |
| tree1m | 10 × 10 × 10 三层树，每个叶目录 1000 个文件 | 1001111 |
| dirs200k | 1000 个分组 × 200 个叶目录，每个叶目录 1 个文件 | 401001 |
| hl50k | 5 万个文件各加 1 个硬链接 | 100001 |
| mix100k | 1000 个目录 × 100 个文件（并发实验的 10 万档） | 101001 |
| deep262k | 二叉分支到第 17 层，每个叶目录 1 个文件 | 393215 |
| deep1m | 二叉分支到第 19 层，每个叶目录 1 个 64 字节文件（`deep1m.sh`，文件占 4 KiB 块） | 1572863 |
| accuracy | 带内容、稀疏文件与硬链接（`accuracy.sh`） | 2342 |

设计阶段写的"宽目录 20 万个文件、深度 64 的分叉树、典型树、20 万个目录的多目录树"没有全部实现：前两者的规模不可行，典型树留待有需要时再加（见[处理记录](../reviews/2026-12-05-remediation.md)的 5-2 节）。

基线（Apple M3，暖缓存，整次命令行 `scan` 与 `du -sk` 的中位数；每棵树预热一次后交替测 3 轮。默认组不传 `--jobs`，用配置解析出的 4 个工作线程；串行组固定 `--jobs 1`）：

| 形态 | 默认扫描 | 默认 `du` | 默认比值 | 默认峰值内存 | 串行扫描 | 串行比值 | 串行峰值内存 |
|---|---|---|---|---|---|---|---|
| wide100k | 0.31 s | 0.31 s | 1.00 | 5 MiB | 0.31 s | 1.00 | 5 MiB |
| tree1m | 4.66 s | 7.78 s | 0.60 | 6 MiB | 7.84 s | 0.99 | 6 MiB |
| dirs200k | 4.43 s | 7.05 s | 0.63 | 105 至 110 MiB | 8.06 s | 1.13 | 105 至 110 MiB |
| hl50k | 0.21 s | 0.21 s | 1.00 | 5 MiB | 0.19 s | 1.00 | 5 MiB |
| mix100k | 0.09 s | 0.22 s | 0.41 | 6 MiB | 0.23 s | 1.10 | 6 MiB |
| deep262k | 6.55 s | 9.88 s | 0.66 | 194 至 200 MiB | 10.88 s | 1.13 | 194 至 200 MiB |
| deep1m | 32.22 s | 52.48 s | 0.61 | 609 至 770 MiB | 55.05 s | 1.13 | 605 至 768 MiB |

读法：NFR-P-04 要求不超过 `du` 的 1.1 倍。默认线程数在七种形态上全部达标（0.41 至 1.00），串行在目录多的形态上仍是 1.10 至 1.13，贴着目标线。成本主要在每个目录约 30 µs 的内核目录读取上，Rust 侧可优化的余量很小。早先串行-only 的基线见[基准报告](../reviews/2026-12-05-benchmark.md)第 13.9 节，本表与并发复测见第 14 章。

方法：

- 吞吐、聚合耗时、提交耗时用 `/usr/bin/time` 加进程内探针测量（决策 12：不引入 criterion）；并发度取 1、2、4、8。
- 暖缓存：重复扫描同一棵树。冷缓存：每次生成一棵新的树，首次扫描就是冷缓存。macOS 上清缓存需要管理员权限，不作为常规手段。
- 峰值内存：macOS 用 `/usr/bin/time -l`，Linux 用 `/usr/bin/time -v`。
- 常驻分配剖析：macOS 在扫描进行中用 `heap -s -H <pid>` 读物理占用、`vmmap -summary <pid>` 读脏页；调用栈用 `MallocStackLogging=1` 启动后以 `malloc_history -invert -callTree` 取样。`maxrss` 含大量干净映射页，只作同环境下的 A/B 相对对照，不作验收尺子。
- 对照：在同一棵树上运行 `du -s`，记录耗时，作为"同一数量级"的参照。
- 产物：Phase 5 的基准报告，结论回填 roadmap.md 与 oq.md。

## 10. 门禁

- 提交前：格式检查、lint、受影响 crate 的测试。整个步骤完成前：全部测试、快照、文档校验。
- `cargo test` 默认包含真实文件系统的测试。它们都跑在临时目录里，秒级完成。
- 基准不进常规检查，按需手动运行。

具体命令见 development/quality-gates.md。
