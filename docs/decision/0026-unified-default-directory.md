# ADR-0026：统一默认配置与数据目录为 `~/.dirscope`

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-06） |
| 决策 | 所有平台的默认配置目录与默认数据目录统一为 `$HOME/.dirscope`，不再使用平台惯例位置 |

## 背景

ADR-0010 与 D-07 按平台惯例定位目录：macOS 用 `~/Library/Application Support/dirscope/`，Linux 用 XDG 的配置与数据目录。实际使用中带来三处代价：

- 同一份配置在 macOS、Linux 上落点不同，`README.md`、`usage.md`、`design/config.md`、`architecture.md` 都要分平台描述，备份说明也要分叉。
- Linux 上配置与数据默认分处两个目录，备份要拼两处；macOS 虽然同目录，路径中间有空格，命令行引用需要额外引号。
- 用户真正关心的是"DirScope 的数据在哪"，一个固定、隐藏、可直接复制的目录比遵循平台惯例更直观。

v0.2.2 尚未广泛使用，此时切换默认位置的一次性成本最低。

## 决策

1. `default_config_dir()` 与 `default_data_dir()` 都返回 `$HOME/.dirscope`；取不到 `HOME` 时仍返回 `ConfigError::HomeNotFound`。
2. `config.toml`、`watchlist.toml`、`dirscope.db` 以及 `locks/`、`logs/` 默认都在该目录，备份就是复制一个目录。
3. 不再读取 `XDG_CONFIG_HOME` 与 `XDG_DATA_HOME`；设置它们不再改变默认位置。
4. `--config`、`--data-dir` 与 `storage.data_dir` 的覆盖优先级不变。只传 `--data-dir` 时，配置与清单仍跟随数据目录，不读写 `~/.dirscope`（NFR-D-02）。
5. 不迁移旧目录数据：旧默认位置的文件原样保留，用户可自行复制；新版本从 `~/.dirscope` 重新开始。

## 备选方案

- 维持平台惯例（ADR-0010 / D-07）：符合系统规范，但跨平台说明与备份操作持续分叉；本决策认为统一目录的收益更大。
- 仅在 macOS 统一，Linux 继续走 XDG：改动更小，但跨平台文档仍要分两套管，收益减半。
- 首次运行自动迁移旧目录：要处理同名冲突、半迁移与回滚，超出本次范围；v0.2 用户量小，接受一次性不迁移。

## 后果

- 升级后若 `~/.dirscope` 为空，需要用户从旧目录手工复制配置、清单与数据库；旧文件不会被删除。
- Linux 上依赖 XDG 环境变量的用户会看到默认位置变化；要沿用原位置，需显式传 `--config` / `--data-dir` 或设置 `storage.data_dir`。
- 备份、清理与故障排查只需瞄准一个目录；用户文档与规格、设计文档同步改为单一位置。
- 若将来要恢复平台惯例，应新增决策记录，不回改本记录。

## 关联

[ADR-0010](./0010-config-layout.md)（目录位置条款被本记录取代）；[ADR-0004](./0004-requirement-rulings.md) 的 D-07；FR-C-09；NFR-D-02；spec.md 第 5 章；design/config.md。
