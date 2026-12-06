# DirScope 文档

## 文档地图

一篇文档只回答一类问题。

| 文档 | 回答的问题 | 所属阶段 |
|---|---|---|
| [task.md](./task.md) | 最初的任务书：产品要求、口径、各阶段的原始指令 | 动工之前 |
| [intent.md](./intent.md) | 为什么做、给谁做、不做什么 | Phase 1 |
| [requirement.md](./requirement.md) | 做什么、边界在哪里、怎么追溯到 task.md | Phase 1 |
| [spec.md](./spec.md) | 对外行为与数值口径：可验证的规格 | Phase 2 与规格定义 |
| [roadmap.md](./roadmap.md) | 按什么顺序做、怎样算完成、有什么风险 | 全程 |
| [oq.md](./oq.md) | 还有哪些没有定论的问题 | 全程 |
| [debt.md](./debt.md) | 还有哪些已经明确、但尚未完成的工作 | 全程 |
| [architecture.md](./architecture.md) | 系统由哪些部分组成、边界在哪里、数据怎么流动 | Phase 3 |
| [decision/](./decision/README.md) | 做过哪些决定，为什么 | 全程 |
| [design/](./design/README.md) | 每个部分具体怎么实现 | Phase 3 |
| [development/](./development/README.md) | 怎么写代码、按什么流程写、门禁是什么 | Phase 4 之前 |
| [reviews/](./reviews/README.md) | 做过哪些评审与基准、发现了什么 | Phase 5 起 |
| [usage.md](./usage.md) | 怎么安装、配置、用命令行和终端界面完成日常操作 | 用户使用 |

## 阅读顺序

- 使用产品：usage.md；需要精确行为口径时再查 spec.md。
- 了解产品：intent.md → requirement.md → roadmap.md。
- 评审设计：architecture.md → decision/ 里待评审的记录 → design/。
- 开始实现：development/ → roadmap.md 的 4-1 → 这一步对应的 design/ 文档。
- 查看验证结果：reviews/ 的索引 → 最新一组评审报告、基准报告、处理记录、验收记录。
- 接手当前工作：debt.md 的债务清单 → roadmap.md 第 2 章的未完成项 → 它引用的决策与设计；已完成的临时计划归档见验收记录第 11 章。

## 维护规则

1. **单一事实来源**。同一件事只在一处写全，其他地方用链接。当前的划分：

   | 内容 | 唯一的出处 |
   |---|---|
   | 需求编号（FR、NFR）与优先级 | requirement.md |
   | 裁决（G、A、D） | decision/0004 与相关的决策记录 |
   | 对外行为、键位、配置键 | spec.md |
   | 类型名与模块名 | architecture.md 第 5 章、design/domain-model.md |
   | 步骤编号与完成标志 | roadmap.md |
   | 风险（R、T、AR） | roadmap.md 第 5 章 |
   | 开放问题（V、OQ） | oq.md |
   | 评审项（RV）、基准读数、处理与验收的证据 | reviews/ 里最新的一组评审文档 |
   | 评审后怎么处理的决定 | decision/0016 |

   plans/ 是临时目录：计划只描述"接下来做什么"。执行过程中产生的、需要长期保留的内容（决定、实测数据、执行证据、已知限制）要及时移到上表对应的文档里，然后删除执行完的计划。

2. **放不进任何一篇的内容**，先问它回答哪个问题，再决定去哪里；都放不进去就新开一篇，不要塞进现有的文档。
3. **改决策不改历史**。变更时新增一篇决策记录，旧记录只改状态。
4. **有了结论的开放问题**移出 oq.md，并把结论落到对应的文档。
5. **任何文档改动之后**运行 `node scripts/check-docs.mjs`。

## 交叉引用的写法

- 编号直接写：需求 `FR-W-01`、`NFR-P-02`；裁决 `G-01`、`A-04`、`D-07`；风险 `R-01`、`T-03`、`AR-01`；开放问题 `V-03`、`OQ-05`；不变量 `I-1`。
- 章节用 `文件名.md §2.3` 的形式。同一篇文档内部可以省略文件名。
- 文件用相对链接，例如 `[design/scanning.md](./design/scanning.md)`。

## task.md §14 交付物对照

| task.md 要求的交付物 | 对应的文档 |
|---|---|
| 产品需求文档 | intent.md、requirement.md |
| MVP 范围与功能优先级 | requirement.md 第 3 章 |
| 技术对比与推荐 | [decision/0001-tech-stack.md](./decision/0001-tech-stack.md) |
| 软件架构文档 | architecture.md |
| 数据模型与持久化设计 | design/domain-model.md、design/persistence.md |
| 扫描与存储计量设计 | design/scanning.md、design/accounting.md、spec.md 第 2 章 |
| TUI 交互与布局方案 | spec.md 第 4 章、design/tui.md |
| 开发路线图 | roadmap.md |
| 风险评估与未决决策 | roadmap.md 第 5 章、oq.md、decision/ |

## 状态

Phase 1 至 Phase 6 已完成并确认。MVP 评审的 39 条评审项全部关闭，处理决定见 [ADR-0016](./decision/0016-mvp-review-remediation.md)，执行证据见[处理记录](./reviews/2026-12-05-remediation.md)。扫描默认使用 4 个工作线程（[ADR-0015](./decision/0015-bounded-concurrency.md)）。第二段 P1 第一批 7-1 至 7-6 已完成，见 [roadmap.md](./roadmap.md) 第 2 章与[验收记录](./reviews/2026-12-05-acceptance.md) 第 5 至 11 章；Linux 端的手工验收已取消，如实记为未验证。
