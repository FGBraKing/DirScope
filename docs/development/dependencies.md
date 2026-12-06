# 依赖清单与政策

| 状态 | 已确认（2026-12-05） |

## 1. 政策

1. 能用标准库解决就不加依赖。
2. 新增生产依赖必须先登记到下面的表里，并得到业主确认。清单以外的 crate 出现在 `Cargo.toml` 里视为违规。
3. 不用 git 依赖，不用需要联网或后台服务的依赖。
4. 许可证限定在 MIT、Apache-2.0、BSD-2、BSD-3、ISC、Zlib、Unicode-3.0。
5. `Cargo.lock` 提交进仓库。升级依赖单独成一个提交。
6. 版本用语义化范围的默认写法。Ratatui 写 `0.30`：按 0.x 的语义化规则，它不会自动升到 0.31。
7. 每个步骤结束时跑一次 `cargo tree --workspace --depth 1`，直接依赖与本表逐行对照。

## 2. 生产依赖

| crate | 用途 | 用在 | 必要性 | 说明 |
|---|---|---|---|---|
| ratatui | TUI 框架 | tui | 必须 | [ADR-0001](../decision/0001-tech-stack.md)，当前锁定 `0.30` |
| crossterm | 终端事件与原始模式 | tui | 必须 | ratatui 0.30 不再重导出 crossterm，官方要求直接依赖；版本与 ratatui 传递依赖一致（0.29） |
| clap | 命令行参数解析 | cli | 必须 | 用 derive 特性。手写解析的代价大，帮助文本的质量也差 |
| serde | 序列化与反序列化 | core、cli | 必须 | 配置文件与 JSON 输出；tui 不直接依赖 |
| serde_json | JSON 输出与解析 | cli | 必须 | |
| toml | 两个 TOML 文件的读写 | core | 必须 | [ADR-0010](../decision/0010-config-layout.md) |
| rusqlite | SQLite 驱动 | core | 必须 | [ADR-0007](../decision/0007-persistence-engine.md)。`bundled` 特性，构建时需要 C 编译器 |
| globset | 排除规则的 glob 匹配 | core | 必须 | ripgrep 用的同一个实现，`**` 的语义可靠 |
| thiserror | 错误类型的派生 | core | 建议 | 可以手写 `Display` 替代，但样板代码多 |
| tracing | 结构化日志 | cli | 建议 | 只有 CLI 直接记录日志；core 与 tui 不直接依赖 |
| tracing-subscriber | 日志输出 | cli | 建议 | 只用写入文件的格式化层 |
| jiff | 时间：本地时区显示、RFC 3339 解析 | core | 建议 | 绝对时间按本地时区显示需要时区数据库，标准库没有；cli 不直接依赖 |
| uuid | 监控目录的标识 | core | 建议 | `v4` 特性 |
| unicode-width | 计算显示宽度 | tui | 建议 | ratatui 已经传递依赖，这里只是直接声明使用 |

合计 13 个直接依赖。OQ-16 的候选依赖 rustix 与 nix 按建议不引入。

## 3. 开发依赖

| crate | 用途 | 引入步骤 | 必要性 |
|---|---|---|---|
| tempfile | 集成测试的临时目录（core、tui、cli） | 4-2 | 必须 |
| criterion | 性能基准 | 5-1 | 必须 |

## 4. 明确不引入

| crate 或类别 | 原因 |
|---|---|
| tokio 及其他异步运行时 | [ADR-0006](../decision/0006-no-async-runtime.md) |
| anyhow | 统一用 `ServiceError`，命令行入口直接匹配 |
| crossbeam-channel | 标准库的通道够用：界面上只有一个消费者 |
| libc | 判定错误码用 `std::io::Error::raw_os_error` 即可 |
| insta | 界面快照用黄金文件加 `TestBackend` 自己比对 |
| assert_cmd、predicates | 用 `std::process::Command` 启动真实二进制 |
| proptest | 用固定种子的随机树生成器 |
| 任何统计、遥测、自动更新的 crate | 产品离线运行，不发起网络请求 |

## 5. 确认方式

第 2 节的 13 个生产依赖已于 2026-12-05 由业主确认，文首状态同步为"已确认"。之后的变更走同一个流程：先登记，再引入；清单以外的 crate 出现在 `Cargo.toml` 里视为违规。
