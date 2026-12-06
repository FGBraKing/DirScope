# 2026-12-06 代码评审整改计划

| 项 | 内容 |
|---|---|
| 状态 | 待业主确认；确认前不执行，确认后按批次推进 |
| 起草日期 | 2026-12-06 |
| 依据 | [2026-12-06 代码评审报告](../reviews/2026-12-06-code-review.md) 的 CR-01 至 CR-33 |
| 目标分支 | `dev`；每批一个原子提交；不推送 |
| 完成定义 | 每批先写能失败的测试再修，门禁全绿，证据写入独立整改记录，最后删除本计划 |

## 1. 执行纪律

1. **一次一批**。上一批的测试、门禁与证据收口后才开始下一批，不攒未验证改动。
2. **失败测试先行**。每条缺陷先有能复现它的测试或探针；修完必须证明该测试由红转绿。CR-01 已有临时探针证据，正式修复时把它变成常驻 golden。
3. **决策与实现分离**。需要业主裁决的口径放在 P0，不边改边猜。决策写入 [decision/](../decision/README.md)，涉及规格与用户可见行为的同步写入正式文档。
4. **证据留痕**。每批在 `docs/reviews/2026-12-06-remediation.md`（执行时新建）追加一段，记录提交号、真实命令输出、修复前后对比；没有证据不标完成。
5. **门禁**。每批至少跑：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`node scripts/check-docs.mjs`。改动触及扫描内存布局时，按 ADR-0025 追加 heap-bench 并同步阈值。
6. **提交与推送**。 Conventional Commits，一提交一批；日常停在 `dev`；推送必须业主明确指示。
7. **计划是临时态**。完成一批就在第 2 章标记；整份完成后删除本文件，结论以 git 历史与正式文档为准。

## 2. 批次总览

| 批次 | 目标 | 评审项 | 规模 | 前置 | 状态 |
|---|---|---|---|---|---|
| P0 | 决策对齐，解除后续批次阻塞 | 4 个未决口径 | S | 无 | 待业主确认 |
| P1 | 修复已实测复现的列表滚动回归 | CR-01 | S | 无 | 待业主确认 |
| P2 | 资源边界与快赢 | CR-04、CR-14、CR-27、CR-28、CR-29、CR-30 | S | 无 | 待业主确认 |
| P3 | 扫描引擎串行/并行语义一致 | CR-02、CR-03 | M | 无 | 待业主确认 |
| P4 | 协调器生命周期与取消语义 | CR-05、CR-06、CR-12、CR-19、CR-20 | M | P0 的取消裁决 | 待业主确认 |
| P5 | 落盘原子性与错误分类 | CR-07、CR-17、CR-18 | S | 无 | 待业主确认 |
| P6 | 存储契约与读一致性 | CR-08、CR-13、CR-15、CR-16 | L | P0 的持久化与路径裁决 | 待业主确认 |
| P7 | CLI 契约统一 | CR-09、CR-10、CR-24 | M | P0 的部分成功裁决 | 待业主确认 |
| P8 | TUI 健壮性与信息密度 | CR-11、CR-21、CR-22、CR-23、CR-31、CR-33 | M | P1 | 待业主确认 |
| P9 | 测试 hygiene 与文档同步 | CR-25、CR-26、CR-32 | S | P1 至 P8 | 待业主确认 |

## 3. 批次明细

### 3.1 P0 决策对齐

- **目标**：把"改法有多种合理选择"的四个口径定下来，避免后续批次返工。
- **待裁决项**：
  - D-1：CLI 部分成功的 JSON 契约——保持 `ok:true` 并在 `data.failed` 表达业务失败，还是改为 `ok:false` 带明细？影响 CR-09。
  - D-2：`cancel()` 的返回语义是"已请求取消"还是"已取消成功"，以及 late-cancel 是否必须在提交前阻断落库？影响 CR-12、CR-06。
  - D-3：是否持久化 `ErrorList.by_kind`（新增表/列意味着 schema 版本与迁移）？影响 CR-08。
  - D-4：`ScanScope::Subtree` 是否改成 `RelativeSubtreePath` newtype（公开 API 变更）？影响 CR-15。
- **产出**：每项一条决策记录；需要改规格或用户可见行为的同步到 [spec.md](../spec.md) 与根 [README.md](../../README.md)；不裁决的项保留现状并在正式文档记为已知限制，不进入实现批次。
- **验收**：四项都有明确结论与落点；`node scripts/check-docs.mjs` 通过。
- **风险**：本批不产代码，风险是决策拖延导致 P4/P6/P7 无法开始。

### 3.2 P1 列表滚动回归（CRITICAL）

- **目标**：消除唯一已实测复现的缺陷，恢复虚拟化列表的正常显示。
- **做法**：先把评审探针变成常驻 golden（60 行、按 `End`/`PgUp` 后断言可见行数与光标行），确认失败；再在 `crates/tui/src/render.rs` 两处渲染构造局部 `ListState`（`offset=0`、`selected=Some(cursor-start)`，光标不在窗口内用 `None`），不传全局 state。
- **触及文件**：`crates/tui/src/render.rs`、`crates/tui/tests/snapshots.rs`、对应 `.snap`。
- **验收**：滚动后整屏仍在 10 行以上；光标所在行被高亮；新增 golden 由红转绿；TUI 全量测试与四项门禁全绿。
- **风险**：golden 变化需逐个查看，不接受批量覆盖。

### 3.3 P2 资源边界与快赢

- **目标**：用最小改动关闭 6 条边界问题，不碰设计口径。
- **做法**：按失败测试先行分别处理：
  - CR-04：clap 层 `value_parser = 0..=MAX_JOBS`，`resolve_jobs` 二次 clamp，补超大值拒绝测试。
  - CR-14：遍历侧计数与字节累加统一 `saturating_add`，与 `DirTotals::add_assign` 口径一致；注入极值测试。
  - CR-27：抽分配字节 helper，统计与进度共用，补 `blocks=None` 断言。
  - CR-28：配置摘要对 patterns 做长度前缀或稳定序列化，补逗号碰撞测试。
  - CR-29：`aggregate` 收窄为 `pub(crate)` 或返回 `Result`，补非法 parent 测试。
  - CR-30：测试用 `queued_count` 改 `#[cfg(test)]` 或 `pub(crate)`。
- **触及文件**：`crates/cli/src/main.rs`、`crates/core/src/scan/policy.rs`、`crates/core/src/scan/mod.rs`、`crates/core/src/domain/error.rs`、`crates/core/src/config/digest.rs`、`crates/core/src/accounting/aggregate.rs`、`crates/core/src/service/coordinator.rs`。
- **验收**：每项有失败测试；四项门禁全绿；未改变扫描内存布局，无需 heap-bench。
- **风险**：`aggregate` 签名变化可能影响调用点，先全仓引用核对。

### 3.4 P3 扫描引擎串行/并行语义一致

- **目标**：让 `jobs=1` 与 `jobs>1` 对同一棵树给出一致结果，且 worker panic 不挂死。
- **做法**：先加 `jobs=1/4` 挂载点 parity 测试与 worker panic 注入测试，确认失败；再在串行遍历过滤 `mount_skipped`，并用 RAII guard 保证 panic 时 `active` 递减且设置 `abort`，主线程发现 finished/panic 后唤醒其它 worker。
- **触及文件**：`crates/core/src/scan/mod.rs`、`crates/core/src/scan/tests.rs`。
- **验收**：parity 测试断言挂载点 `direct_files/logical_size` 为 0；panic 注入在有限时间内返回 `Internal`；四项门禁全绿。
- **风险**：worker 同步逻辑敏感，需在单核与多核各跑一次；不改内存布局。

### 3.5 P4 协调器生命周期与取消语义

- **目标**：关闭 shutdown/enqueue 竞态、reset 与阻塞扫描交错、late-cancel 落库、超时语义与锁错误分类。
- **前置**：P0 的 D-2 已裁决。
- **做法**：为每条竞态先写能制造交错时序的测试（用通道或 hold 放行，不用固定 sleep 对齐）；再在 `enqueue` 锁内复查 `stop`，shutdown 同临界区清理；为扫描引入 generation/epoch，reset 后拒绝旧提交；提交前复查取消 token；shutdown 用单一 deadline；`try_lock` 区分 `WouldBlock` 与其它 I/O 错误。
- **触及文件**：`crates/core/src/service/coordinator.rs`、`crates/core/src/service/inner.rs`、`crates/core/src/service/app.rs`、`crates/core/src/service/queries.rs`、`crates/core/src/service/tests.rs`。
- **验收**：五条回归测试修复前失败、修复后通过；无残留 Queued 任务；shutdown 总耗时不超过约定 timeout；四项门禁全绿。
- **风险**：epoch 可能影响公共 API 语义，按 D-2 的裁决收口，不悄悄改行为。

### 3.6 P5 落盘原子性与错误分类

- **目标**：消除 watchlist 丢失条目与损坏恢复的半恢复状态。
- **做法**：先补落盘失败注入与并发 add/remove 测试、WAL rename 失败注入；再把校验、内存变更与持久化放入同一写锁临界区，临时文件改唯一后缀并 fsync 父目录；损坏恢复先改 sidecar 再改主库或失败回滚；schema 查询按 `rusqlite` 扩展错误码分类，避免误判 Busy/CANTOPEN。
- **触及文件**：`crates/core/src/service/app.rs`、`crates/core/src/config/watchlist_file.rs`、`crates/core/src/storage/sqlite/mod.rs`、`crates/core/src/service/mod.rs`。
- **验收**：三类失败注入测试由红转绿；恢复失败后原文件仍在原位；四项门禁全绿。
- **风险**：watchlist 文件格式不变，避免影响人工编辑配置的用户。

### 3.7 P6 存储契约与读一致性

- **目标**：让错误分类、失败尝试、子树路径与视图读取都有可靠契约。
- **前置**：P0 的 D-3、D-4 已裁决；P5 已完成。
- **做法**：先补 1500+ 错误的分类合计断言、提交失败后的 attempt 断言、非法子树路径拒绝断言、并发提交下视图一致性断言；再按裁决持久化 `by_kind`、提交失败 best-effort `record_attempt`、引入 `RelativeSubtreePath`、为视图提供 bundle 查询或一致性读事务。
- **触及文件**：`crates/core/src/domain/error.rs`、`crates/core/src/domain/scan.rs`、`crates/core/src/service/inner.rs`、`crates/core/src/service/queries.rs`、`crates/core/src/service/app.rs`、`crates/core/src/storage/sqlite/` 相关文件。
- **验收**：`sum(by_kind) == total` 在大错误量下成立；提交失败可见；越界子树路径被拒绝；视图字段同属一个 scan_id；四项门禁全绿。
- **风险**：schema 迁移必须可回滚，迁移测试覆盖新旧库；公开 API 变更按 P8 规范留迁移路径。

### 3.8 P7 CLI 契约统一

- **目标**：让 `--json` 失败、部分成功、SIGINT 与日志轮转都有确定行为。
- **前置**：P0 的 D-1 已裁决。
- **做法**：先补启动失败信封、全失败 add、部分失败 scan、SIGINT 的端到端断言；再在 `run` 集中 `emit_failure`；检测到中断先调用 `service.cancel` 让扫描走不提交的受控路径再退出 130；长命令补安全点；日志轮转加跨进程锁且仅在成功打开新 active 后提交状态。
- **触及文件**：`crates/cli/src/main.rs`、`crates/cli/src/signal.rs`、`crates/cli/src/commands/mod.rs`、`crates/cli/src/output/json.rs`、`crates/cli/src/logging.rs`、`docs/design/cli.md` 与用户可见文档。
- **验收**：失败路径 stdout 有合法信封且退出码一致；SIGINT 实测 130；并发 CLI 日志不丢备份；四项门禁全绿。
- **风险**：SIGINT 时序需真实进程冒烟，不只跑单测。

### 3.9 P8 TUI 健壮性与信息密度

- **目标**：异常路径恢复终端、错误不再被静默丢弃，并补齐详情与窄屏信息。
- **前置**：P1 已完成，golden 基线稳定。
- **做法**：实现 RAII `TerminalGuard` 统一恢复终端；`notice` 加类型与过期/确认且进度优先；用户动作错误写入 notice；`PgDn` 上限裁剪；运行时损坏用 `Overlay::Fatal` 并给恢复入口；输入线程异常退出时主循环以超时退出；补排序键文案、Warning/Estimated 样式、详情字段与宽度分档。
- **触及文件**：`crates/tui/src/lib.rs`、`crates/tui/src/app.rs`、`crates/tui/src/render.rs`、`crates/tui/src/event.rs`、`crates/tui/src/strings.rs`、`crates/tui/src/theme.rs`、golden 快照。
- **验收**：正常/错误/panic 三路径终端恢复有实测记录；运行时损坏态有 golden；滚动与窄屏快照逐个审阅；四项门禁全绿。
- **风险**：golden 批量变化要逐个看，避免把回归写进基线。

### 3.10 P9 测试 hygiene 与文档同步

- **目标**：让测试稳定、文档与代码一致，收口整轮整改。
- **做法**：把 16 ms 帧预算断言移到 ignored/benchmark；`UPDATE_SNAPSHOTS` 严格判 `== "1"`；用通知式等待替换固定 sleep 同步；同步当前态文档里已删除的类型名、README 的 `top_files.count` 范围、依赖清单、CHANGELOG 未发布条目与 spec 的全局选项；把空的 workspace lint 表填实或删除。
- **触及文件**：`crates/tui/tests/snapshots.rs`、`crates/tui/tests/snapshot_support/mod.rs`、`crates/core/src/service/tests.rs`、根 `Cargo.toml` 与 [docs/](../README.md) 下相关文档、根 [README.md](../../README.md)、根 [CHANGELOG.md](../../CHANGELOG.md)。
- **验收**：四项门禁全绿；release 构建通过；文档校验通过的文档数正确；整改记录齐全。
- **风险**：纯文档改动不跑全量测试即可，但整轮收口仍跑一遍全量。

## 4. 依赖与推进顺序

| 依赖 | 说明 |
|---|---|
| P0 → P4、P6、P7 | 三个批次的行为口径必须先定；未裁决的条目降级为已知限制，不实现 |
| P1 → P8 | TUI golden 基线先稳定，后续界面改动才有可比性 |
| P2、P3 | 可并行准备，但按"一次一批"分别提交与验证 |
| P5 → P6 | 存储恢复路径先收口，再动 schema 与读一致性 |
| P9 | 必须最后做，否则文档同步会追着代码变动反复改 |

## 5. 完成后的收尾

1. 在 `docs/reviews/2026-12-06-remediation.md` 汇总每批的提交、失败测试证据与未验证项。
2. 更新 [debt.md](../debt.md)：已关闭的债务从清单移除，明细保留结论与证据位置。
3. 更新根 [CHANGELOG.md](../../CHANGELOG.md) 的 `Unreleased`：按用户可见变化记录，不写内部重构细节。
4. 确认 [reviews/README.md](../reviews/README.md) 索引含整改记录；`node scripts/check-docs.mjs` 通过。
5. 删除本计划文件；保持 `dev` 分支、不推送。
