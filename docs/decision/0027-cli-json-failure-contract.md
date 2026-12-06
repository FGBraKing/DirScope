# ADR-0027：`--json` 信封的 `ok` 跟随退出码

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-06） |
| 决策 | 失败信封的 `ok` 与退出码一致：退出码 0 为 `true`，非 0 为 `false`；部分失败仍保留 `data` 明细 |

## 背景

[design/cli.md](../design/cli.md) 第 4 章把 `ok: false` 定义为失败信封，第 7 章把退出码 3 定义为部分失败，`--json` 的 SIGINT 路径也写 `ok: false`。当前实现却让 `add` 全部失败（退出码 2）与 `scan` 部分失败（退出码 3）输出 `ok: true`；路径解析与 `open_service` 失败只写标准错误，完全没有信封。脚本按 `ok` 判断会把失败当成功，退出码与信封自相矛盾。

## 决策

1. `ok = (exit_code == 0)`。所有非 0 退出码（1、2、3、130）都必须输出 `ok: false` 的合法信封。
2. 部分失败（退出码 3）的 `error.code = "partial_failure"`，`error.exit_code = 3`；`data` 仍保留 `added` / `failed` 或 `results` 等明细，不丢业务信息。
3. 启动与分派失败（路径解析、`open_service`、启动 TUI 前置条件）统一由 `run` 发出失败信封，`command` 字段在已知时填写，未知时填空字符串。
4. `schema_version` 保持 1：信封**结构**未变，这次只是把 `ok` 的取值修正回已经写入设计的语义。

## 备选方案

- 保持 `ok: true` + `data.failed`：完全兼容现有消费者，但 `ok` 无法作为成功信号，与 SIGINT 已实现的契约和退出码都不一致，本决策不采用。
- 把部分成功另造一个状态字段（如 `status: "partial"`）：表达力更强，但增加消费者理解成本；退出码 3 已经承载该信息，无需重复。

## 后果

- 按 `ok` 判断脚本行为的用户会看到失败被正确识别；依赖旧行为（从 `ok: true` 的 `data.failed` 里找失败）的脚本要改为读 `error` 与退出码。
- CLI 需要在 `run` 集中一处 `emit_failure`，覆盖此前直接 `?` 返回的路径；实现落在 CR-09 批次，并有端到端断言。

## 关联

[2026-12-06 代码评审报告](../reviews/2026-12-06-code-review.md) CR-09；[design/cli.md](../design/cli.md) 第 4、7 章；[spec.md](../spec.md) 第 3 章。
