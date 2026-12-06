# ADR-0029：持久化 `ErrorList.by_kind`

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-06） |
| 决策 | 每次扫描的分类计数随快照落库，读取直接返回完整 `by_kind`，不再从最多 1000 条明细反推 |

## 背景

`ErrorList.by_kind` 在扫描期间保存完整分类计数，但 `insert_scan` 只写 `errors_total`，`insert_errors` 最多写 `MAX_STORED_ERRORS` 条明细；读取侧 `error_counts` 对 `scan_errors` 做 `GROUP BY`。超过 1000 条错误时分类合计最多 1000，而 `total` 是完整数，界面与 JSON 的分类分布失真，无法判断主导错误类型。

## 决策

1. 新增 `scan_error_counts`（或等价的列）随每次扫描提交保存 `by_kind` 的逐类计数；`errors_total` 仍保存完整总数。
2. 读取 `ErrorList` 时直接使用持久化计数，断言 `sum(by_kind) == total`；子树刷新按分类做差量更新。
3. schema 版本递增，迁移覆盖新旧库：旧库按现有 `scan_errors` 明细回填可得部分，历史扫描总数可能大于分类合计，作为已知限制记录，不改写历史 `total`。
4. 明细表仍最多 1000 条，用于定位具体错误，不再承担分类统计职责。

## 备选方案

- 不持久化、文档记为已知限制：零迁移成本，但大目录的观测性缺口永久保留，本决策不采用。
- 把 `by_kind` 序列化成快照表的一个 JSON 列：改动更小，但查询与差量更新不如关系表直接，本决策不采用。

## 后果

- schema 迁移与新旧库测试成为 P6 的硬门槛；迁移失败必须可回滚。
- 分类统计在大错误量下与总数一致；`top_files` 与快照保留策略不受影响。

## 关联

[2026-12-06 代码评审报告](../reviews/2026-12-06-code-review.md) CR-08；[spec.md](../spec.md) 错误分类条款；[design/persistence.md](../design/persistence.md)。
