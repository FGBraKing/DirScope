# DirScope 文档

## 文档地图

一篇文档只回答一类问题。

| 文档 | 回答的问题 | 所属阶段 |
|---|---|---|
| [intent.md](./intent.md) | 为什么做、给谁做、不做什么 | Phase 1 |
| [requirement.md](./requirement.md) | 做什么、边界在哪里、怎么追溯到 task.md | Phase 1 |
| [spec.md](./spec.md) | 对外行为与数值口径：可验证的规格 | Phase 2 与规格定义 |
| [roadmap.md](./roadmap.md) | 按什么顺序做、怎样算完成、有什么风险 | 全程 |
| [oq.md](./oq.md) | 还有哪些没有定论的问题 | 全程 |
| [architecture.md](./architecture.md) | 系统由哪些部分组成、边界在哪里、数据怎么流动 | Phase 3 |
| [decision/](./decision/README.md) | 做过哪些决定，为什么 | 全程 |
| [design/](./design/README.md) | 每个部分具体怎么实现 | Phase 3 |
| [development/](./development/README.md) | 怎么写代码、按什么流程写、门禁是什么 | Phase 4 之前 |
| [reviews/](./reviews/README.md) | 做过哪些评审与基准、发现了什么 | Phase 5 起 |
| [plans/](./plans/) | 按阶段推进的实施计划，以及评审后的处理计划 | 全程 |

## 阅读顺序

- 了解产品：intent.md → requirement.md → roadmap.md。
- 评审设计：architecture.md → decision/ 里待评审的记录 → design/。
- 开始实现：development/ → roadmap.md 的 4-1 → 这一步对应的 design/ 文档。
- 查看验证结果：reviews/ 的索引 → 最新一篇评审报告与基准报告；处理计划在 plans/。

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
   | 评审项（RV）与基准读数 | reviews/ 里最新的一组评审文档 |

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

Phase 1 至 Phase 4 已完成并确认（Phase 4 于 2026-12-05 通过 MVP 评审）。Phase 5 进行中：5-0 稳定化已完成；5-1 并发在验收后重开，原型在三种形态上过了 30% 门槛，是否并入待业主决定；5-2 的欠账已补测，数据在[基准报告](./reviews/2026-12-05-benchmark.md)第 13 章；5-3 剩余的真实终端手工验收由业主执行。MVP 验收标准五条中三条勾选，两条保持开放，理由见 [roadmap.md](./roadmap.md) 第 3 章。执行状态见 [plans/2026-12-05-remediation-plan.md](./plans/2026-12-05-remediation-plan.md) 第 4.8 节。
