# ADR-0023：TUI 延后执行整库完整性检查

| 项 | 内容 |
|---|---|
| 状态 | 被 [ADR-0024](./0024-cli-deferred-check.md) 取代（2026-12-06） |
| 决策 | CLI 子命令在打开存储时同步执行 `quick_check`；TUI 跳过该检查先渲染首帧，在后台线程检查，失败时以状态行提示恢复入口 |

## 背景

design/service.md 第 4 章一直要求打开存储后跑一次 `PRAGMA quick_check`。它扫描整个数据库文件，耗时随文件体积增长：本机 412 MiB 的实测缓存上约 503 ms，release 版 `dirscope list` 的 500 ms 几乎全部花在这里。TD-01 的白屏修复后，业主实测有缓存时首帧接近 1 s，主要瓶颈就是这次同步检查。缓存是可重建的派生数据，不值得让每次启动都等待一次全文件扫描。

## 决策

1. `SqliteStore` 拆出 `open_deferred_check`：仍读 16 字节文件头、打开连接、读 schema 并执行迁移，但不跑 `quick_check`；另提供 `integrity_check()` 供按需调用。`AppService::open` 保持原行为，`AppService::open_deferred_check` 走跳过检查的分支。
2. CLI 子命令继续用 `AppService::open`，行为不变。TUI 用 `AppService::open_deferred_check`，并在启动辅助线程时另起一个线程调用 `verify_storage()`，结果以 `UiEvent::Integrity` 送回主循环。
3. 检查失败不阻断界面：状态行显示 `cache check failed: <原因> (restart with --recover-cache)` 并触发重绘。文件头、schema 或迁移失败仍在打开阶段按原路径进入阻断错误界面，`--recover-cache` 与 TUI 恢复入口照旧可用。

## 备选方案

- **移除启动检查**：首帧同样快，但每次启动都不再验证整库；业主明确选择保留检查，只改变执行时机。
- **首帧后同步检查**：仍会卡住第一次交互，没有解决体感问题。
- **缓存检查结果到 sidecar 文件**：能跳过未变化库的检查，但要多维护一个事实来源，且无法覆盖页被原地写坏的情况。

## 后果

- 有缓存的 TUI 首帧不再受库体积影响：412 MiB 缓存上实测首帧约 5 ms（修复白屏前后用 PTY 量测），检查仍在后台执行。
- CLI 子命令的启动耗时不变，仍是约 500 ms；本决策只优化 TUI。
- 完整性检查从"打开时阻断"变成"打开后告警"，因此首帧到告警之间有一个时间窗；这段时间内查询仍按 SQLite 的常规错误路径报错，不会被静默吞掉。
- 若将来要求损坏库在任何查询前都必须被拦截，应重新评估本决策，而不是把同步检查挪回启动路径。

## 关联

- 规格：[spec.md](../spec.md) 第 4 章；设计：[design/service.md](../design/service.md) 第 4 章、[design/persistence.md](../design/persistence.md)、[architecture.md](../architecture.md) 第 4.1 节。
- 债务：[debt.md](../debt.md) TD-01；证据：[reviews/2026-12-05-acceptance.md](../reviews/2026-12-05-acceptance.md) §12.5、[benchmark.md](../reviews/2026-12-05-benchmark.md) 第 5 章。
