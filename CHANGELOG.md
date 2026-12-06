# Changelog

本文件记录 DirScope 各版本的用户可见变化，格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循语义化版本。尚未发布的改动放在 `Unreleased`。

## [Unreleased]

## [0.2.3] - 2026-12-06

### Changed

- 默认配置与数据目录统一为 `~/.dirscope`（macOS 与 Linux 相同），不再使用 macOS Application Support 与 Linux XDG 位置；旧目录数据不自动迁移（ADR-0026）。
- `--jobs` 超过 64 现在被拒绝；扫描计数在极值时饱和而非溢出，进度字节在缺少 `st_blocks` 时按逻辑大小计算。
- 缓存 schema 升到 v3，错误分类计数完整落库；超过 1000 条错误明细时分类合计仍等于总数。
- `--json` 的 `ok` 跟随退出码：部分失败输出 `ok:false`，同时在 `data` 保留成功与失败明细；启动失败现在也输出 JSON 失败信封（ADR-0027）。
- 扫描取消后不再提交结果；重置缓存后启动的旧扫描不能写回过期数据（ADR-0028）。
- 子树路径为空、绝对路径或含 `..` 时在扫描启动前被拒绝（ADR-0030）。
- 视图构建改为单个数据库事务快照，并发提交不再让同一屏的不同字段来自不同快照。
- 终端输入失败会让界面明确退出而不是卡住；状态栏消息按类型区分并自动过期，扫描进度不再被旧错误遮挡。

### Fixed

- 修复虚拟化列表滚动超过一屏后只剩一行、光标高亮错位的问题。
- 修复监控清单落盘失败时内存与文件不一致、并发写临时文件碰撞的问题。
- 修复协调器 shutdown/enqueue 竞态、worker panic 挂起、shutdown 超时翻倍等问题。
- 修复 TUI 异常退出不恢复终端、用户动作错误被静默丢弃的问题。
- 扫描提交失败现在会在状态里记录失败原因，且不会掩盖原始扫描错误。
- 运行时发现缓存损坏时显示与启动失败一致的恢复屏，`r` 可直接重置缓存并重进界面。
- 排序菜单改用可读文案（如 `size ↓`）；估算与警告行使用对应主题色；详情面板在宽终端显示规范路径、扫描起止与耗时、配置摘要和覆盖配置，窄终端只保留核心字段。

## [0.2.2] - 2026-12-06

### Performance

- 扫描期节点数组直接构造为 `DirRecord`，遍历字段外置到 `ScanScratch` 旁表，消除转换期两份数组并存；统计计数收窄为 `u32`（ADR-0025）。
- Top-N 候选按配置容量预分配并在访问结束收缩，默认 `top_files=10` 的带文件形态从约 1925 降到 1563 字节/目录；NFR-M-02 改为按目录数计量的存活堆口径，阈值 A=450、B=1750 字节/目录（ADR-0025）。
- 在真实 home 目录（214,160 个目录、1,584,979 个文件）交叉核对，`top_files=10` 串行扫描 maxrss 约 1.75 KiB/目录，与 MemFs 存活堆模型同量级；结果记入 ADR-0025。

### Added

- `[top_files] count` 允许 `0..=100`：0 关闭 Top-N 并保留目录级聚合，默认仍为 10（ADR-0020）。

### Changed

- `top_files.count` 上限仍为 100，约 11 KB/目录（百万目录约 11 GB）的代价写入 ADR-0020/0025 与配置文档，本批不压低上限。
- SQLite 读回超大计数值改为饱和转换，历史库超过 `u32::MAX` 时不再读取失败。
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

[Unreleased]: https://github.com/FGBraKing/DirScope/compare/v0.2.3...HEAD
[0.2.3]: https://github.com/FGBraKing/DirScope/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/FGBraKing/DirScope/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/FGBraKing/DirScope/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/FGBraKing/DirScope/releases/tag/v0.2.0
