# 详细设计：配置

| 项 | 内容 |
|---|---|
| 对应需求 | FR-C-01 至 FR-C-10、FR-W-05 至 FR-W-08 |
| 关联规格 | spec.md 第 5 章（键位、默认值与示例是这里的硬性输入） |
| 关联决策 | [ADR-0004](../decision/0004-requirement-rulings.md) 中的 G-05、G-09、G-12、D-07、D-10；[ADR-0010](../decision/0010-config-layout.md)；[ADR-0020](../decision/0020-top-n-files.md)、[ADR-0021](../decision/0021-history-snapshots-and-trend.md) |
| 位置 | `crates/core/src/config/` |

## 1. 模块划分

| 文件 | 内容 |
|---|---|
| `mod.rs` | 对外接口与 `ConfigError` |
| `paths.rs` | 配置目录与数据目录的定位 |
| `app_config.rs` | `config.toml` 的结构、加载、校验 |
| `watchlist_file.rs` | `watchlist.toml` 的结构、读写 |
| `input_path.rs` | 用户输入路径的规范化与校验 |
| `digest.rs` | 配置摘要 |
| `format.rs` | 展示用的格式化函数：大小、时间、相对时间 |

## 2. 目录位置（paths.rs）

| 平台 | 配置目录 | 默认数据目录 |
|---|---|---|
| macOS | `~/Library/Application Support/dirscope/` | 与配置目录相同 |
| Linux | `$XDG_CONFIG_HOME/dirscope`，未设置时为 `~/.config/dirscope` | `$XDG_DATA_HOME/dirscope`，未设置时为 `~/.local/share/dirscope` |

优先级与规则：

- 配置文件的位置：命令行 `--config <file>` 优先，它所在的目录同时作为配置目录（清单文件也在这里）。
- 只给出 `--data-dir` 而没有 `--config` 时，配置目录取数据目录：`config.toml`（不存在则用默认值）与 `watchlist.toml` 都在这里。这样 `--data-dir` 单独就能把一次运行完全隔离，不读写平台默认的配置目录（NFR-D-02）。
- 数据目录：命令行 `--data-dir`，其次是配置里的 `storage.data_dir`，最后是平台默认值。
- `config.toml` 不存在时使用默认值，不自动创建。`watchlist.toml` 不存在时视同空清单。
- 数据目录不存在时创建，连同 `locks/` 与 `logs/`。
- 取不到用户主目录时返回 `ConfigError::HomeNotFound`。

macOS 上配置与数据默认在同一个目录，备份就是复制这一个目录。

## 3. config.toml 的结构（app_config.rs）

```rust
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub scan: ScanConfig,
    pub exclude: ExcludeConfig,
    pub refresh: RefreshConfig,
    pub history: HistoryConfig,
    pub top_files: TopFilesConfig,
    pub display: DisplayConfig,
    pub storage: StorageConfig,
}

pub struct ScanConfig {
    /// 0 表示使用内置默认值。
    pub jobs: usize,
    pub include_hidden: bool,
    /// 默认 false；true 时扫描跟随链接（ADR-0022）。
    pub follow_symlinks: bool,
    pub same_filesystem: bool,
    pub dedupe_hardlinks: bool,
}
pub struct ExcludeConfig { pub patterns: Vec<String> }
pub struct RefreshConfig { pub on_startup: bool, pub schedule: String }
/// enabled 只接受 true；retain 默认 5、允许 2..=20（ADR-0021）。
pub struct HistoryConfig { pub enabled: bool, pub retain: u32 }
/// 每目录保留的 Top-N 数，默认 10，允许 0 到 100；0 关闭。
pub struct TopFilesConfig { pub count: usize }
pub struct DisplayConfig {
    pub size_basis: String,
    pub units: String,
    pub precision: u8,
    pub relative_time: bool,
    pub stale_after: String,
    pub color: String,
}
pub struct StorageConfig { pub data_dir: Option<PathBuf> }
```

默认值以 spec.md 第 5 章的表为准，实现在 `Default` 里。

校验规则：

| 键 | 规则 | 违反时 |
|---|---|---|
| `scan.jobs` | 0 至 64 的整数，0 表示内置默认值（ADR-0015） | 错误 |
| `scan.follow_symlinks` | 布尔值，默认 `false`；`true` 开启跟随（ADR-0022） | 非布尔值报错 |
| `scan.same_filesystem`、`scan.include_hidden`、`scan.dedupe_hardlinks` | 布尔 | 错误 |
| `exclude.patterns` | 每一项是合法的 glob | 错误，报出是哪一项 |
| `refresh.schedule` | `never` 或正时间段（`s`/`m`/`h`/`d`，见 ADR-0017） | 错误：非法或零值 |
| `top_files.count` | `0..=100` 的整数，0 关闭（ADR-0020） | 错误，指出完整键路径 |
| `history.enabled` | 只接受 `true`（ADR-0021） | 警告：`false` 等其他值被忽略，历史始终生效 |
| `history.retain` | `2..=20` 的整数，默认 `5`（ADR-0021） | 错误，指出 `history.retain`；生效于全量提交的保留清理 |
| `display.size_basis` | `allocated` 或 `logical` | 错误 |
| `display.units` | `binary` 或 `decimal` | 错误 |
| `display.precision` | 0 到 3 | 错误 |
| `display.stale_after` | 时间段字符串（如 `24h`、`30m`），大于 0 | 错误 |
| `display.color` | `auto`、`always`、`never` | 错误 |
| `storage.data_dir` | 存在时是路径字符串 | 错误 |
| 未知键 | 不在已知的键路径表里 | 警告，指出完整的键路径 |

`top_files.count = 0` 关闭 Top-N 并保留目录级聚合；上限 100 时每目录约 11 KB、百万目录约 11 GB，属于用户自选代价（ADR-0020）。

## 4. watchlist.toml 的结构（watchlist_file.rs）

```rust
#[derive(Serialize, Deserialize)]
pub struct WatchlistFile {
    #[serde(default, rename = "watch")]
    pub watches: Vec<WatchFile>,
}

#[derive(Serialize, Deserialize)]
pub struct WatchFile {
    pub id: String,
    pub path: String,
    pub added_at: String,
    #[serde(default, skip_serializing_if = "WatchOverrides::is_default")]
    pub overrides: WatchOverrides,
}
```

- 清单在内存里是 `Vec<Watch>`，按添加顺序排列。界面上的排序是展示时的事。
- 逐条校验：`id` 是 32 位十六进制、`path` 是绝对路径、`id` 不重复。
- 任何一条不合格，整个清单视为损坏，返回 `ConfigError::WatchlistInvalid`，报告是第几条、什么问题。此时不加载清单，也不做启动对账，避免误删数据。
- 覆盖配置为默认值时不写入文件，保持清单简洁。
- `overrides.exclude` 在合成扫描配置时追加到全局规则之后。

## 5. 加载流程

1. 定位文件。
2. 读取。文件不存在则用默认值。
3. 解析 TOML。语法错误报出行号与列号。
4. 解析成通用的值树，与已知的键路径表比对，未知键记为告警。
5. 解析成类型化的结构并做类型校验。
6. 补默认值。
7. 返回配置与告警列表。

告警列表由展示层展示：界面启动时提示，命令行写到标准错误。

**未知键只告警**是为了向前兼容：旧版本的程序读取新版本写的清单时不会失败。

**加载失败时的行为**：

| 场景 | 界面 | 命令行 |
|---|---|---|
| `config.toml` 损坏 | 进入阻断错误屏，说明原因并给退出入口；不构造 `App`，不扫描 | 报错，退出码 2 |
| `watchlist.toml` 损坏 | 同上 | 同上 |

阻断错误屏见 design/tui.md 第 11 章；RV-33 之后数据库损坏时可提供缓存恢复入口。

## 6. 原子写入

写 `watchlist.toml` 时：

1. 在同一目录下写临时文件 `watchlist.toml.tmp-<pid>`。
2. 刷盘。
3. 改名覆盖目标文件。同一文件系统内改名是原子的。
4. 任何一步失败都删除临时文件，返回 `ConfigError::Io`。

写入的内容带一段固定的文件头注释，说明这个文件由程序维护、写入时注释会丢失。

## 7. 配置摘要（digest.rs）

- 从合成后的 `ScanPolicy` 选择会影响计量合计的字段做规范化序列化：字段按固定顺序，排除规则保持原顺序。
- `scan.jobs` 与 `top_files.count` 不进入摘要：前者不改变结果，后者只改变每目录保留的候选条数，不改变合计口径（ADR-0020）。
- `scan.follow_symlinks` 进入摘要：它改变扫描口径与体积合计，摘要不同时快照不可比（ADR-0022）。
- 取 FNV-1a 64 位哈希，格式化成 16 位十六进制，作为 `config_digest`。
- 不用标准库的哈希器，因为它的输出不保证跨 Rust 版本稳定。
- 用途：比较的两份快照摘要不同时不显示增减量（design/accounting.md）；详情弹层趋势的首尾摘要不同时差值显示 `-`（ADR-0021）。`history.retain` 不进入摘要。

## 8. 路径输入的规范化与校验（input_path.rs）

```rust
pub struct PathCheck {
    /// 规范化之后用于展示的绝对路径。
    pub normalized: PathBuf,
    pub exists: bool,
    pub is_dir: bool,
    pub readable: bool,
    pub is_symlink: bool,
    /// 与现有监控目录路径相同。
    pub duplicate_of: Option<WatchId>,
    /// 被哪些现有监控目录包含。
    pub covered_by: Vec<WatchId>,
    /// 包含哪些现有监控目录。
    pub covers: Vec<WatchId>,
}
```

- **规范化**只处理字符串：展开 `~` 与 `~/`，相对路径拼上当前工作目录，清理 `.`、`..` 与重复的分隔符。不访问文件系统。
- **校验**通过 `FsBackend` 完成：是否存在、是否目录、是否可读，`canonicalize` 得到规范路径。
- **重复**：规范路径与现有监控目录相同。添加时拒绝。
- **重叠**：规范路径构成祖先与后代的关系。添加时允许，只提示。
- 符号链接作为监控目录时提示，仍然允许添加。

## 9. 展示用的格式化（format.rs）

大小、时间、相对时间的格式化放在 core，界面与命令行共用同一份实现，避免两边口径不一。

| 函数 | 说明 |
|---|---|
| `format_size(bytes, units, precision)` | `binary` 用 KiB、MiB、GiB、TiB；`decimal` 用 KB、MB、GB、TB |
| `format_relative_time(then, now)` | `now` 由调用方传入，保证可测试 |
| `format_absolute_time(ts)` | 本地时区 |
| `format_duration(d)` | 扫描耗时与已用时间 |
