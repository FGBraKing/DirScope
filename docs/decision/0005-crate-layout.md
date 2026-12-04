# ADR-0005：crate 结构

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-05） |
| 决策 | 工作区包含三个 crate：`dirscope-core`、`dirscope-tui`、`dirscope`（cli，二进制）。依赖方向固定为 cli → tui → core |

## 背景

task.md §7 要求清晰的模块边界。边界如果只靠约定，随时间容易松动，尤其是"展示层不得接触文件系统与数据库"这条。候选做法有三种：单个 crate 加模块、三个 crate、每个逻辑组件一个 crate。

## 决策

- **core**（`crates/core`）：领域模型、配置、文件系统抽象、扫描引擎、存储计量、持久化、应用服务。
- **tui**（`crates/tui`）：Ratatui 界面，只依赖 core 的 service 与 domain。
- **cli**（`crates/cli`，二进制 `dirscope`）：参数解析、输出、装配、退出码；依赖 core 与 tui。

## 备选方案

- 单个 crate 加模块：工具链最简单，但展示层与核心的边界只靠模块可见性和约定约束。
- 每个逻辑组件一个 crate（八个左右）：隔离最强，但每个边界都要设计跨 crate 的公开接口，样板和沟通成本对当前规模偏重。

## 后果

- "展示层不接触文件系统与数据库"由编译器强制。
- `cargo test -p dirscope-core` 不需要编译 Ratatui 与 Crossterm，核心测试迭代更快。
- core 内部的八个逻辑组件仍然是模块，边界靠可见性与 lint 规则约束，规则见 development/conventions.md 第 8 节。
- Ratatui 升级带来的破坏性变更只影响 tui crate。

## 关联

[ADR-0001](./0001-tech-stack.md)；architecture.md 第 3 章；development/dependencies.md。
