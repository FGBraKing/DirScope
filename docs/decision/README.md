# 决策记录（decision/）

这里存放 DirScope 的全部决策：架构决策记录（ADR）、选型结论、需求裁决。一篇记录只讲一个决策；需求裁决因为条目多，汇总在一篇里。

## 索引

| 编号 | 标题 | 状态 | 结论 |
|---|---|---|---|
| [ADR-0001](./0001-tech-stack.md) | 技术栈选型 | 已确认 | Rust + Ratatui |
| [ADR-0002](./0002-target-platforms.md) | MVP 目标平台 | 已确认 | macOS 与 Linux |
| [ADR-0003](./0003-history-snapshot-scope.md) | 历史快照的范围 | 已确认（P1 部分由 ADR-0021 取代） | MVP 只保留上一份 |
| [ADR-0004](./0004-requirement-rulings.md) | 需求裁决汇总 | 已确认 | G、A、D 三类共 36 条 |
| [ADR-0005](./0005-crate-layout.md) | crate 结构 | 已确认（2026-12-05） | core、tui、cli 三个 crate |
| [ADR-0006](./0006-no-async-runtime.md) | 不引入异步运行时 | 已确认（2026-12-05） | 线程加通道 |
| [ADR-0007](./0007-persistence-engine.md) | 持久化引擎 | 已确认（2026-12-05） | SQLite 单文件库 |
| [ADR-0008](./0008-scan-engine-structure.md) | 扫描引擎结构 | 已确认（2026-12-05） | 目录队列、两阶段聚合、单事务提交 |
| [ADR-0009](./0009-filesystem-abstraction.md) | 文件系统抽象层 | 已确认（2026-12-05） | `FsBackend` trait，真实与内存两种实现 |
| [ADR-0010](./0010-config-layout.md) | 配置文件形态 | 被 ADR-0026 取代（2026-12-06） | 两个 TOML 文件 |
| [ADR-0011](./0011-subtree-refresh-storage.md) | 子树刷新的存储语义 | 已确认（2026-12-05） | 原地替换，祖先重算 |
| [ADR-0012](./0012-exclude-pattern-semantics.md) | 排除规则的匹配语义 | 已确认（2026-12-05） | 任意层级同名条目，`*` 跨分隔符 |
| [ADR-0013](./0013-directory-inode-overhead.md) | 目录自身 inode 占用 | 已确认（2026-12-05） | D-08 计入；Linux 生效，APFS 等效为 0 |
| [ADR-0014](./0014-path-accessibility.md) | 路径可访问性不做缓存 | 已确认（2026-12-05） | 查询时用规范路径实时派生 |
| [ADR-0015](./0015-bounded-concurrency.md) | 扫描默认使用有界并发 | 已确认（2026-12-05） | 默认 4 与逻辑核心数的较小者 |
| [ADR-0016](./0016-mvp-review-remediation.md) | MVP 评审后的处理决定 | 已确认（2026-12-05） | 14 项，第 5 项由 ADR-0015 取代 |
| [ADR-0017](./0017-runtime-refresh.md) | 运行期刷新策略 | 已确认（2026-12-06） | 默认 5 分钟扫描、30 秒相对时间 |
| [ADR-0018](./0018-breadcrumb-navigation.md) | 面包屑路径导航 | 已确认（2026-12-06） | `b` 进入选择，`h/l` 切层，Enter 跳转；不新增布局行 |
| [ADR-0019](./0019-protected-path-hint.md) | 受保护路径的授权提示 | 已确认（2026-12-06） | 四处常见 macOS 路径，TUI 与 CLI 都提示；不改错误分类与 schema |
| [ADR-0020](./0020-top-n-files.md) | Top-N 大文件 | 已确认（2026-12-06） | 每目录有界 Top-N，schema v2 单独存表，Top-N 去重独立于计量合计 |
| [ADR-0021](./0021-history-snapshots-and-trend.md) | 历史快照与趋势 | 已确认（2026-12-06） | `retain` 生效，默认 5、允许 2..=20；详情弹层显示文本趋势与首尾差值 |
| [ADR-0022](./0022-symlink-following.md) | 跟随符号链接与环检测 | 已确认（2026-12-06） | 默认关闭；配置开启后按 `(dev, ino)` 祖先栈检测环，仍遵守 `same_filesystem` |
| [ADR-0023](./0023-deferred-integrity-check.md) | TUI 延后执行整库完整性检查 | 被 ADR-0024 取代（2026-12-06） | CLI 同步检查的条款已取代；TUI 先出首帧、后台检查仍有效 |
| [ADR-0024](./0024-cli-deferred-check.md) | CLI 延后检查与显式 check 命令 | 已确认（2026-12-06） | 普通 CLI 子命令跳过整库检查；`dirscope check` 显式同步检查 |
| [ADR-0025](./0025-scan-memory-budget.md) | 扫描内存预算改为按目录数计量的存活堆口径 | 已确认（2026-12-06） | 以每目录存活堆字节取代 30% 相对下降目标；TD-02 以"目标被取代"关闭 |
| [ADR-0026](./0026-unified-default-directory.md) | 统一默认配置与数据目录为 `~/.dirscope` | 已确认（2026-12-06） | 全平台统一到 `$HOME/.dirscope`，不再使用平台惯例位置 |
| [ADR-0027](./0027-cli-json-failure-contract.md) | `--json` 信封的 `ok` 跟随退出码 | 已确认（2026-12-06） | 非 0 退出码一律 `ok:false`，部分失败保留 `data` 明细 |
| [ADR-0028](./0028-cancel-semantics.md) | `cancel()` 表示已请求取消，提交前复查 | 已确认（2026-12-06） | 取消后不落库；CLI 的 SIGINT 先取消再退出 130 |
| [ADR-0029](./0029-persist-error-kind-counts.md) | 持久化 `ErrorList.by_kind` | 已确认（2026-12-06） | 分类计数随快照落库，`sum(by_kind)==total`；schema 递增 |
| [ADR-0030](./0030-subtree-path-validation.md) | 子树路径在公共入口校验，不引入 newtype | 已确认（2026-12-06） | 拒绝空/绝对/`..` 路径，保持 `ScanScope` 公开形状 |

## 状态流转

待评审 → 已确认 →（被取代 或 已废弃）

- **待评审**：已经形成结论和理由，等待评审。
- **已确认**：业主确认，后续实现必须遵守。
- **被取代**：被后续记录取代。文首状态改为"被 ADR-xxxx 取代"，正文保留不删。
- **已废弃**：决策不再适用，且没有替代者。

状态后面一律写明日期。改决策不改历史：需要变更时新增一篇记录，不回改旧记录的结论。

## 模板

```markdown
# ADR-xxxx：标题

| 项 | 内容 |
|---|---|
| 状态 | 待评审 / 已确认（日期）/ 被 ADR-xxxx 取代 / 已废弃 |
| 决策 | 一句话 |

## 背景
为什么需要这个决策：触发问题、约束。

## 决策
决定了什么。

## 备选方案
考虑过的其他做法，以及没有采用的原因。

## 后果
带来的好处、代价和约束；需要重新评估的条件。

## 关联
相关的需求、规格、设计文档和其他记录。
```

## 什么值得记一篇

- 有两个以上合理选项，并且选择会长期影响代码结构或用户可见行为。
- 取舍不明显，将来有人会问"为什么不用另一种"。

实现细节写进 design/，还没有结论的问题写进 oq.md，都不在这里展开。
