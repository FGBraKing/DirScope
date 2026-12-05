# 编码规范

## 1. 工具链

- Rust stable，edition 2024。本机的两个工具链（1.99.0 与 1.100.1）都可以用，以 `rust-toolchain.toml` 固定其一。
- 格式化用 rustfmt 的默认配置，不加自定义的 `rustfmt.toml`。格式没有商量余地。
- lint 用 clippy 的默认 lint 组，警告视为错误。不启用 `pedantic` 与 `nursery`。
- 调用 cargo、rustc 一律写绝对路径 `$HOME/.cargo/bin/`：GUI 启动的 Agent 拿不到 shell 的 PATH。

## 2. 安全与禁用项

- **不写 `unsafe`**。MVP 没有需要它的地方。将来如果需要，必须有对应的决策记录。
- 库代码里不写 `unwrap()`、`expect()`、`todo!()`、`unimplemented!()`。core 与 tui 的 `lib.rs` 顶部用 clippy 的 lint 把它们设为错误，确有必要的例外逐处 `#[allow]` 并写明理由。
- 互斥锁中毒不 panic：用 `unwrap_or_else(|e| e.into_inner())` 取回数据。
- 不在代码里拼接 SQL，全部语句参数化。

## 3. 命名

| 对象 | 规则 | 例子 |
|---|---|---|
| 类型、trait、枚举变体 | 大驼峰 | `ScanOutcome`、`FsBackend`、`ScanState::Incomplete` |
| 函数、方法、字段、模块、局部变量 | 蛇形 | `commit_full_scan`、`dir_stats` |
| 常量、静态量 | 全大写下划线分隔 | `MAX_STORED_ERRORS`、`DEFAULT_JOBS` |
| 布尔值 | `is_`、`has_`、`should_` 开头，或本身就是形容词 | `is_set`、`has_partial_refresh` |
| 带单位的量 | 单位写在后缀 | `elapsed_ms`、`allocated_size_bytes` |
| 标识符 | 用 newtype，不用裸字符串或整数 | `WatchId`、`DeviceId`、`ScanId` |

类型名与模块名以 architecture.md 第 5 章和 design/domain-model.md 为准，不另起名字。

## 4. 错误处理

- 每层一个错误枚举，用 thiserror 派生：`ConfigError`、`WatchlistError`、`ScanFatalError`、`StorageError`、`ServiceError`、`TuiError`。汇总关系见 architecture.md 第 11 章。
- 库函数返回 `Result`，不 panic。panic 只代表程序缺陷。
- 条目级的扫描错误是数据（`ErrorEntry`），不是 `Result` 的错误分支。
- 错误信息用英文，说明发生了什么；用户能处理的错误还要说明下一步。
- 不引入 anyhow。命令行的入口直接匹配 `ServiceError`。

## 5. 日志

- 用 tracing，目标名用模块路径。
- 级别的约定：

| 级别 | 用在 |
|---|---|
| `error` | 需要用户处理的事：提交失败、配置损坏 |
| `warn` | 可恢复的异常：未知的配置键、对账删除了孤儿数据 |
| `info` | 一次扫描的开始、结束、提交耗时 |
| `debug` | 单个用例的进入与退出 |

- 逐条目处理的热路径上不打日志，也不做堆分配、不持有跨越系统调用的锁。
- 界面模式下日志只写文件（数据目录的 `logs/`）。标准输出被界面占用。

## 6. 时间

- 时间一律通过 `Clock` trait 获取，不在业务代码里直接调用系统时间。测试用固定时钟，界面的快照才稳定。
- 存储与 JSON 用 UTC；只有展示时才转成本地时区。

## 7. 注释与文档

- 模块顶部用 `//!` 写职责与边界：它做什么、不做什么、依赖谁。
- 对外公开的项写 `///`，说明契约而不是复述签名。
- 注释解释"为什么这样做"。代码本身已经说明"做了什么"的地方不写注释。
- 代码与注释用英文。中文只出现在 docs/ 里。
- 2026-12-05（6-4）已清理历史遗留的中文内部注释与散落的命令行文案：Rust 代码与注释全英文，命令行文案集中在 `cli/src/output/messages.rs`，界面文案集中在 `tui/src/strings.rs`。

## 8. 可见性与边界

- core 里只有两个模块对外公开：`domain` 与 `service`。其余模块（`fs`、`scan`、`accounting`、`storage`、`config`）是 crate 私有的，展示层需要的东西由 `service` 重新导出。
- 模块内部的东西默认私有，需要跨模块时先写 `pub(crate)`，确有必要才 `pub`。
- 依赖方向由编译器保证：cli → tui → core。core 不依赖任何展示层 crate。
- 展示层不得调用 `std::fs` 访问用户目录，也不得直接打开数据库。这两件事分别只属于 core 的 fs 与 storage。

## 9. 用户可见文案

- 英文。界面的文案集中在 `tui/src/strings.rs`，命令行的在 `cli/src/output/`。
- core 里错误的 `Display` 文本也是用户可见文案，保持稳定，测试会断言它们。
- 需要给用户看的符号约定：`≈` 表示估算，`!` 表示警告。

## 10. 测试代码

- 测试名说明被测的行为与条件：`scan_returns_incomplete_when_child_is_denied`。
- 每个测试独立、可重复、不依赖执行顺序，不依赖真实用户目录。
- 优先用 `MemFs`；只有平台相关行为才用真实文件系统加临时目录。
- 不用 `sleep` 做同步。并发测试用通道或 `MemFs` 的 `hold` 与放行来对齐时机。
- 断言失败时的信息要能定位问题：带上路径、种子或实际的数值。
- 平台不支持的用例跳过并输出原因，不静默通过。
