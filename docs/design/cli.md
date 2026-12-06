# 详细设计：CLI

| 项 | 内容 |
|---|---|
| 对应需求 | FR-K-01 至 FR-K-05 |
| 关联规格 | spec.md 第 3 章（命令、退出码、JSON 约定是这里的硬性输入） |
| 关联决策 | [ADR-0020](../decision/0020-top-n-files.md) |
| 位置 | `crates/cli/src/` |

## 1. 结构

| 文件 | 内容 |
|---|---|
| `main.rs` | 入口：解析参数、分派、返回退出码 |
| `exit.rs` | 退出码常量，以及错误到退出码的映射 |
| `logging.rs` | 日志初始化：写入数据目录的 `logs/` |
| `commands/mod.rs` | 六个子命令的实现与分派 |
| `output/text.rs` | 文本表格输出 |
| `output/json.rs` | JSON 输出结构 |
| `output/mod.rs` | 输出模块入口 |

没有子命令时，由 `main.rs` 的 `start_tui` 判断终端条件并启动界面。

## 2. 命令定义

```rust
#[derive(Parser)]
#[command(name = "dirscope", version, about = "Monitor and explore storage usage of directories")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
    #[arg(long, global = true)] pub config: Option<PathBuf>,
    #[arg(long, global = true)] pub data_dir: Option<PathBuf>,
    #[arg(long, global = true)] pub no_color: bool,
    #[arg(long, global = true)] pub json: bool,
    #[arg(long, global = true, short = 'q')] pub quiet: bool,
    #[arg(long, global = true, short = 'v')] pub verbose: bool,
}

pub enum Command {
    Add { paths: Vec<PathBuf> },
    Remove { path: PathBuf, #[arg(long)] keep_data: bool },
    List { #[arg(long)] sort: Option<SortOpt>, #[arg(long)] ascending: bool },
    Scan { paths: Vec<PathBuf>, #[arg(long)] all: bool, #[arg(long)] jobs: Option<usize> },
    Status,
    Report {
        path: Option<PathBuf>,
        #[arg(long, default_value_t = 1)] depth: u32,
        #[arg(long)] top: Option<usize>,
    },
}
```

规则：

- `scan` 的路径与 `--all` 必须二选一，都不给或都给都是用法错误。
- `remove` 与 `report` 的路径参数按规范化后的路径匹配清单；匹配不上报错，退出码 2。
- `report --top N` 只为报告中的目录补查 Top-N；不传 `--top` 时保持原有输出结构，不查也不输出 Top-N。
- `--json` 对所有子命令有效；`dirscope` 不带子命令时忽略它。
- 用法错误由 clap 报告，退出码 2。

## 3. 处理流程

1. 解析参数。
2. 初始化日志。级别：默认 `info`，`--verbose` 为 `debug`。活动文件达到 10 MiB 时轮转为 `dirscope.log.1`，只保留一份备份。
3. `AppService::open`。失败时把错误写到标准错误，按错误类型退出。
4. 执行命令的处理函数，返回输出结构或 `ServiceError`。
5. 输出。`--json` 时把 JSON 写到标准输出；否则写文本表格。诊断信息与告警一律走标准错误。
6. `--quiet` 时不输出告警与进度，只输出结果或错误。

## 4. JSON 结构

所有命令共用一个信封：

```json
{
  "schema_version": 1,
  "command": "list",
  "ok": true,
  "data": {},
  "warnings": []
}
```

失败时：

```json
{
  "schema_version": 1,
  "command": "add",
  "ok": false,
  "error": { "code": "path_not_found", "message": "...", "exit_code": 2 },
  "warnings": []
}
```

约定：

- 大小同时给字节数（整数）与格式化字符串，后者以 `_human` 结尾。
- 估算值的数字旁带 `estimated: true`。
- 时间是 RFC 3339 UTC。
- `schema_version` 是整数，结构有不兼容变化时加一。
- `ok` 跟随退出码：退出码 0 为 `true`，非 0 为 `false`（含退出码 3 的部分失败）；部分失败仍在 `data` 里保留 `added` / `failed` / `results` 明细（ADR-0027）。

各命令 `data` 的内容：

| 命令 | `data` 的字段 |
|---|---|
| `list`、`status` | `watches`：每个监控目录的 `id`、`path`、`state`、`stale`、`missing`、`allocated_size`、`logical_size`、`total_files`、`total_dirs`、`scanned_at`、`delta`、`estimated`、`overlap`（`covered_by` 与 `covers`）、`error_count` |
| `add` | `added`（`id` 与 `path`）、`failed`（`path` 与 `reason`） |
| `remove` | `removed`（`id`）、`data_deleted` |
| `scan` | `results`：每个监控目录的 `id`、`path`、`state`、`scope`、两个口径的大小、`error_count`、`duration_ms`；另有汇总 `incomplete` 与 `failed` 的数量 |
| `report` | `generated_at`、`watches`：每个监控目录的合计与 `children`（按 `--depth` 递归）；传入 `--top N` 时，每个 `children` 项增加 `top_files`（`name`、`allocated_size`、`logical_size`），未传时省略该字段 |

`state` 的取值与 `DisplayStatus` 的小写形式一致：`queued`、`running`、`missing`、`never_scanned`、`stale`、`incomplete`、`complete`。

## 5. 文本输出

- 表格的列之间用两个空格分隔，不画竖线。大小右对齐。
- 状态列用简短的文字：`ok`、`incomplete`、`stale`、`missing`、`never`、`scanning`。
- 颜色只在标准输出是终端、并且没有指定 `--no-color` 时使用。`--json` 时从不着色。
- `report` 用缩进的树形输出，深度受 `--depth` 限制。传入 `--top N` 时，各报告目录在目录行后追加 Top-N 行，格式为 `  name  allocated: X  logical: Y`；未传时不输出。

## 6. 进度显示

| 情况 | 行为 |
|---|---|
| 标准错误是终端，且没有 `--quiet` | 单行进度，用回车刷新：`Scanning /path... 123,456 entries  45.6 MiB/s  00:12` |
| 标准错误不是终端，或指定了 `--quiet` | 不输出进度 |
| `--json` | 进度仍然走标准错误。标准输出只有可被管道解析的 JSON |

Ctrl-C：取消当前扫描并尽快退出，退出码 130。未完成的扫描不提交。退出前向标准错误打印中断提示；`--json` 时向标准输出写 `ok: false` 的失败信封（`error.code = "interrupted"`、`error.exit_code = 130`）。

## 7. 退出码

| 退出码 | 触发 |
|---|---|
| 0 | 成功 |
| 1 | 运行时错误：存储错误、内部错误 |
| 2 | 用法错误、配置错误、路径校验失败、清单错误 |
| 3 | `scan` 里至少有一个监控目录的结果是不完整或失败；`add` 里部分路径失败 |
| 130 | Ctrl-C |

错误到退出码的映射集中在 `exit.rs`：`ConfigError`、`WatchlistError`、`InvalidArgument` 为 2；`StorageError` 与其余为 1。

## 8. 启动界面的条件

没有子命令时启动界面，前提是标准输出是终端，并且 `TERM` 已设置且不是 `dumb`。不满足时报错退出，退出码 2，提示可用的子命令。这样 `dirscope > out.txt` 之类的误用不会把界面画进文件。
