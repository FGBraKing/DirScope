# Changelog

本文件记录 DirScope 各版本的用户可见变化，格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循语义化版本。尚未发布的改动放在 `Unreleased`。

## [Unreleased]

### Changed

- CI 自动化门禁收敛为仅 Ubuntu（`ubuntu-latest`）；macOS 不再作为 CI 平台要求。

## [0.2.1] - 2026-12-06

### Fixed

- TUI 启动白屏：事件循环原先先阻塞等事件再画帧，导致首帧必须按键才出现；现在先画首帧。业主已在真实终端复测，不按键即出现总览。
- 技术债务 TD-01 关闭；H-3 / NFR-P-01 判定通过。

### Added

- `dirscope check`：显式执行整库完整性检查，支持 `--json` 与 `--recover-cache`；普通 CLI 命令不再为验证缓存而扫描整库。
- 总览每行显示监控目录的完整路径，所有行共用列宽以保持统计列对齐。
- `docs/usage.md` 用户使用手册（0.2.0 期间加入，0.2.1 随发布一并交付）。

### Performance

- TUI 把整库 `quick_check` 挪到首帧后后台执行：412 MiB 缓存上实测约 503 ms 的检查不再挡住首帧，首帧约 5 ms。
- 普通 CLI 子命令同样跳过整库检查：`dirscope list` 从约 500 ms 降到约 8–12 ms。需要主动验证时运行 `dirscope check`（约 506 ms）。

### Changed

- CI 改为仅 `workflow_dispatch` 手动触发，升级到 `actions/checkout@v7`、`actions/setup-node@v7` 与 Node 26，去掉非必要步骤与冗余配置以节省额度。
- 完整性检查时机由 ADR-0023 与 ADR-0024 记录；ADR-0023 的 CLI 条款被 ADR-0024 取代。
- 设计债务清单只保留未完成项，已完成项的结论留在明细。

## [0.2.0] - 2026-12-05

### Added

- 离线只读的目录占用查看器：监控目录、扫描计量、CLI 与终端界面。
- 运行期定时刷新、有界历史快照与详情弹层趋势、面包屑导航、每目录 Top-N 大文件。
- 符号链接跟随与环检测、受保护路径的授权提示、双方言 DDL 与 schema v2。
- macOS 与 Ubuntu 双平台门禁（当时配置；现已收敛为仅 Ubuntu）。

### Changed

- MVP 评审的 39 条评审项全部关闭；Windows 支持改为不排期。

### Performance

- 扫描时延迟生成相对路径、默认不跟随符号链接时共享空祖先栈，降低次要分配。

[Unreleased]: https://github.com/FGBraKing/DirScope/compare/v0.2.1...HEAD
[0.2.1]: https://github.com/FGBraKing/DirScope/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/FGBraKing/DirScope/releases/tag/v0.2.0
