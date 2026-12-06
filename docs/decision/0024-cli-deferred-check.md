# ADR-0024：CLI 延后检查与显式 check 命令

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-06） |
| 决策 | 普通 CLI 子命令不再在打开存储时跑整库 `quick_check`；新增 `dirscope check` 显式执行它，保留 `--recover-cache` 恢复入口 |

## 背景

ADR-0023 让 TUI 把整库检查挪到首帧之后，但 CLI 子命令仍在打开时同步检查。本机 412 MiB 缓存上这一步约 503 ms，而 `list`、`status`、`report` 本身只需几毫秒。CLI 进程短命，"首帧后异步检查"在这里没有直接对应物：若在进程退出前 join 后台线程，命令总时长不变；若不 join，进程退出会杀掉线程，检查等于没跑，还会造成"已经验证过"的错觉。

## 决策

1. 所有普通 CLI 子命令（`add`、`remove`、`list`、`scan`、`status`、`report`）用 `AppService::open_deferred_check`，跳过 `quick_check`，其余检查（文件头、schema、迁移、启动对账、路径规范化）不变。
2. 新增 `dirscope check` 子命令：用原来的 `AppService::open` 同步执行整库检查，通过则文本输出 `cache ok`、JSON 输出统一信封 `{"command":"check","ok":true,"data":{"ok":true}}` 并返回 0。检查失败沿用打开失败路径：退出码 1，用户可加 `--recover-cache` 把损坏库及 WAL/SHM 改名重建后重试。
3. ADR-0023 的 TUI 部分继续有效；其"CLI 同步检查"条款由本记录取代。

## 备选方案

- **后台线程 + 退出前 join**：命令总时长仍包含 500 ms，没有解决体感问题。
- **后台线程不 join**：进程退出即终止线程，检查不会完成，且无法向用户报告结果。
- **每条命令加 `--verify` 全局开关**：把验证藏进参数里，发现性与脚本可读性都不如独立命令。
- **用 sidecar 文件缓存检查结果**：要维护额外的状态与失效规则，覆盖不了页被原地写坏的情况。

## 后果

- 412 MiB 缓存上 `dirscope list` 从约 500 ms 降到约 8–12 ms（热缓存实测）；TUI 首帧仍约 5 ms。
- `dirscope check` 是唯一仍为全量同步检查的入口，约 506 ms（热缓存实测），耗时随库体积增长。
- 普通命令不再在查询前验证整库结构；损坏可能在读取相关行时才暴露。需要主动确认缓存健康时运行 `check`。
- `check` 的 JSON 输出沿用统一信封，可直接用于脚本；`--recover-cache` 在该命令的同步打开路径中照常生效。

## 关联

- 取代 [ADR-0023](./0023-deferred-integrity-check.md) 的 CLI 条款；TUI 条款继续有效。
- 规格：[spec.md](../spec.md) 第 3 章；手册：[usage.md](../usage.md)；设计：[design/service.md](../design/service.md)、[design/persistence.md](../design/persistence.md)、[architecture.md](../architecture.md) 第 4.1 节。
- 实测：[benchmark.md](../reviews/2026-12-05-benchmark.md) 第 5 章。
