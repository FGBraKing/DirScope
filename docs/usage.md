# DirScope 用户使用手册

本手册回答一个问题：**装好 DirScope 之后，怎么用它查看和管理目录的存储占用**。
它只讲用户能观察到的行为；行为口径与精确定义见 [spec.md](./spec.md)，内部设计见
[architecture.md](./architecture.md)。

DirScope 离线运行，对被监控目录**只读**：不会删除、移动或修改任何用户文件，也不需要账户或网络。

## 1. 安装与运行要求

- Rust 1.100.1（见仓库根的 `rust-toolchain.toml`）、C 编译器（macOS 为 Xcode 命令行工具的 Apple clang，Linux 为 GCC）。
- 终端至少 80×24 才能获得完整界面；60–79 列和 40–59 列会自动降级布局。
- macOS 与 Linux 都能构建。Linux 属于"能构建、自动化测试通过"的支持级别：验证机为单核，未做性能基准与真实终端手测。

从源码安装：

```bash
git clone https://github.com/FGBraKing/DirScope.git
cd DirScope
git checkout v0.2.2
cargo build --release
./target/release/dirscope --help
```

可执行文件为 `target/release/dirscope`。可把该目录加入 `PATH`，或执行
`cargo install --path .`。仓库提交了 `Cargo.lock`，构建使用锁定的依赖版本。

## 2. 第一次使用

```bash
# 1. 添加一个监控目录（可同时添加多个）
dirscope add ~/Projects

# 2. 确认监控清单
dirscope list

# 3. 扫描（CLI 前台执行并打印进度）
dirscope scan --all

# 4. 打开终端界面浏览
dirscope
```

程序不扫描用户没添加的目录。`add` 逐个校验路径，成功与失败分别报告；重复添加同一路径会报错。
扫描只是把结果缓存下来，之后 `list`、`status`、`report` 与 TUI 都读取缓存，不会重新扫描，除非主动刷新。

首次运行会创建配置与数据。默认位置（macOS 与 Linux 相同，ADR-0026）：

| 平台 | 配置与数据 |
|---|---|
| macOS 与 Linux | `~/.dirscope/` |

其中保存 `config.toml`、`watchlist.toml`、`dirscope.db` 以及 `locks/`、`logs/`；不再读取 XDG 环境变量。

旧默认目录里的数据不会自动迁移；如需沿用，请手工复制到 `~/.dirscope/`，或用下面的选项指向原位置。

可用全局选项 `--config <file>` 覆盖配置文件、`--data-dir <dir>` 覆盖数据目录。只传
`--data-dir <dir>` 时，清单与配置（`watchlist.toml`、可选的 `config.toml`）也放在该目录下，
适合把一次试用或基准完全隔离：

```bash
dirscope --data-dir /tmp/dirscope-demo add ~/Projects
dirscope --data-dir /tmp/dirscope-demo scan --all
dirscope --data-dir /tmp/dirscope-demo list
```

## 3. 命令行

### 3.1 命令一览

| 命令 | 作用 |
|---|---|
| `dirscope` | 不带子命令时启动交互式 TUI（要求 stdout 是终端且 `TERM` 已设置、不为 `dumb`） |
| `dirscope add <path>...` | 添加一个或多个监控目录；逐个校验并报告结果 |
| `dirscope remove <path> [--keep-data]` | 移除监控目录；默认同时删除其扫描缓存，`--keep-data` 保留 |
| `dirscope list [--json] [--sort <field>] [--ascending]` | 列出监控目录与占用，复用总览数据 |
| `dirscope scan <path>... \| --all [--jobs N]` | 扫描指定目录或全部；路径与 `--all` 必须二选一 |
| `dirscope status` | 查看状态；不触发扫描 |
| `dirscope check` | 显式执行整库完整性检查；发现损坏时加 `--recover-cache` 重建 |
| `dirscope report [<path>] [--depth N] [--top N]` | 基于已缓存快照输出占用报告；不触发扫描 |

`list --sort` 接受 `size`（默认，降序）、`name`（升序）、`files`（降序）；`--ascending` 反转
`size` 与 `files` 的方向，`name` 始终升序。

`report` 的默认 `--depth` 为 1；结果包含相对上一份快照的增减量。`--top N` 为每个报告目录附上
按分配大小排序的 Top-N 直属文件：文本行形如 `  big.bin  allocated: 1.2 GiB  logical: 1.1 GiB`，
JSON 中对应字段为 `top_files`（每项含 `name`、`allocated_size`、`logical_size`）；不传 `--top`
时不输出这些内容。

`scan --jobs N` 临时覆盖并发度；不传时用配置中的 `scan.jobs`。

普通命令不会为了验证缓存而扫描整库，启动很快；需要主动确认缓存健康时运行 `dirscope check`，它按库体积耗时（本机 412 MiB 约 0.5 s），通过时输出 `cache ok` 或统一 JSON 信封。

### 3.2 全局选项

| 选项 | 作用 |
|---|---|
| `--config <file>` | 指定配置文件 |
| `--data-dir <dir>` | 指定数据目录 |
| `--json` | 输出机器可读 JSON |
| `--no-color` | 禁用颜色 |
| `-q`, `--quiet` | 抑制进度与告警 |
| `-v`, `--verbose` | 文件日志开到 DEBUG（默认 INFO） |
| `--recover-cache` | 数据库损坏时把旧文件改名保存到数据目录并重建缓存 |

这些选项可以写在子命令前或后。`--verbose` 的日志位于数据目录的 `logs/dirscope.log`；达到 10 MiB 时轮转为 `dirscope.log.1`，只保留一份备份。

### 3.3 输出与退出码

进度与告警走标准错误，标准输出只有结果，便于管道处理。JSON 使用统一信封：
`schema_version`、`command`、`ok`，以及 `data` 或 `error`、`warnings`。大小同时给出整数字节数与
带 `_human` 后缀的格式化字符串；估算值带 `estimated: true`；时间为 RFC 3339 UTC。

| 退出码 | 含义 |
|---|---|
| 0 | 成功 |
| 1 | 运行时错误（数据目录不可写、缓存损坏且无法重建等） |
| 2 | 用法或配置错误（参数非法、路径不存在、配置解析失败） |
| 3 | 部分失败（扫描有不完整或失败的目录；`add` 有部分路径失败） |
| 130 | 被 Ctrl-C 中断 |

Ctrl-C 中断时会在标准错误打印 `interrupted by Ctrl-C, exit code 130`；指定 `--json` 时，标准输出改为给出 `ok: false`、`error.code = "interrupted"`、`error.exit_code = 130` 的失败信封。TUI 退出后，终端恢复时会打印 `dirscope: exit code N`，N 为实际退出码。

## 4. 终端界面（TUI）

### 4.1 两个视图

不带子命令执行 `dirscope` 进入 TUI。空清单时显示"按 `a` 添加第一个目录"，没有扫描数据时显示
"按 `r` 开始扫描"。

- **总览**：一行一个监控目录，行首显示该目录的完整路径，随后是占用、相对上次扫描的增减、文件数与目录数，以及状态。
- **浏览器**：在总览按 `Enter` 进入某个监控目录，逐层查看子目录占用、占比、文件数与目录数。

读图时：`~` 表示估算值；`!` 表示警告（重叠或不完整）；`subset` 表示该目录已被另一个监控目录包含，
合计只计一次；`CHANGE` 是相对上一份快照的增减量，首次扫描显示 `new`，没有可比快照时显示 `-`。

### 4.2 键位

| 按键 | 总览 | 浏览器 |
|---|---|---|
| `↑` `↓` 或 `k` `j` | 移动选择 | 移动选择 |
| `Enter` 或 `→` 或 `l` | 进入监控目录 | 进入子目录 |
| `b` | 无操作 | 进入/退出面包屑选择 |
| `Backspace` 或 `←` 或 `h` | 无操作 | 返回父目录；已在根目录时返回总览 |
| `Esc` | 关闭弹层 | 关闭弹层；没有弹层时返回总览 |
| `PgUp` `PgDn` `Home` `End` | 翻页、跳到首尾 | 翻页、跳到首尾 |
| `r` | 刷新选中的监控目录 | 刷新当前目录（子树） |
| `R` | 刷新全部 | 刷新所属监控目录的全树 |
| `a` | 添加监控目录 | 添加监控目录 |
| `d` | 移除选中的监控目录 | 移除所属监控目录 |
| `s` | 切换排序字段 | 切换排序字段 |
| `i` | 目录详情 | 目录详情 |
| `e` | 错误列表（若有） | 错误列表（若有） |
| `?` | 帮助 | 帮助 |
| `q` | 退出 | 返回总览 |
| `Ctrl-C` | 退出，有扫描在进行时先确认 | 同总览 |

按 `b` 后头部路径切换为从监控根到当前目录的面包屑：选中级用方括号标出，`h`/`←` 向根移动，
`l`/`→` 向当前目录移动，`Enter` 跳转，`Esc` 或 `b` 取消。跳转只读取已扫描数据，不触发新扫描。

按 `i` 打开目录详情，列出当前目录的 Top-N 文件（标题为 `top files: watch root` 或
`top files: <path>`，空列表显示 `no top files`）。详情不触发扫描。

弹层包括：帮助、添加目录（带实时校验）、移除确认、退出确认、排序菜单、错误列表、目录详情与阻断错误。

尺寸降级：60–79 列隐藏路径列，40–59 列只留名称、占用与百分比，小于 40 列或 10 行时只显示一行
"终端过小"，不崩溃也不丢状态。

## 5. 配置

### 5.1 两个文件

| 文件 | 谁维护 | 说明 |
|---|---|---|
| `config.toml` | 人工编辑 | 程序只读不回写，保留注释 |
| `watchlist.toml` | 程序维护 | 记录监控目录与每个目录的覆盖配置；带文件头注释，人类可读、可备份 |

两者默认都在配置目录下（见第 2 章）。语法错误或类型不对时拒绝加载，并报出文件与行号；未知键只告警，不阻止启动。

### 5.2 常用配置项

```toml
[scan]
jobs = 0                    # 0 = 内置默认值（4 与逻辑核心数的较小者）；1 为串行
include_hidden = true
follow_symlinks = false     # 默认关闭；开启会跟随符号链接并检测路径环
same_filesystem = true      # 不跨挂载点
dedupe_hardlinks = true     # 单次扫描内按 inode 去重

[exclude]
patterns = []               # 全局排除规则，glob

[refresh]
on_startup = false
schedule = "5m"             # 运行期每 5 分钟扫描一次；never 关闭

[history]
enabled = true
retain = 5                  # 当前快照 + 4 份历史；允许 2..=20

[top_files]
count = 10                  # 每目录保留的 Top-N；0..=100，0 关闭；100 条约 11 KB/目录

[display]
size_basis = "allocated"    # 或 logical
units = "binary"            # binary（KiB/MiB/GiB）或 decimal（KB/MB/GB）
precision = 1
relative_time = true
stale_after = "24h"
color = "auto"              # auto / always / never

[storage]
data_dir = "/path/to/data"  # 省略时为 ~/.dirscope
```

`scan.jobs` 大于 64 会报错。`history.enabled` 只接受 `true`，其他值告警并忽略（历史始终生效）。`top_files.count = 0` 关闭 Top-N，仍保留目录级聚合；上限 100 时每目录约 11 KB、百万目录约 11 GB，需按内存预算自行取舍（ADR-0020）。
`refresh.schedule` 接受 `never` 或正时间段。改变扫描口径的配置（隐藏条目、跟随符号链接、排除规则、
同文件系统）会使前后快照失去可比性，此时增减量显示 `-`；`jobs`、`top_files.count`、
`history.retain` 不影响可比性。配置在启动时读取，改动后重启 TUI 或重新执行命令。

### 5.3 每个目录的覆盖配置

`watchlist.toml` 由 `add`/`remove` 和 TUI 维护，可手工添加覆盖项：

```toml
# 由 DirScope 维护
[[watch]]
id = "0b1c9f2e"
path = "/Users/me/Projects"

[[watch]]
id = "7d3a51aa"
path = "/Users/me/datasets"
[watch.overrides]
exclude = ["raw/tmp"]       # 追加到全局排除规则之后
same_filesystem = false
```

排除规则是 glob，匹配相对监控目录根的路径：不带斜杠的模式匹配任意层级的同名条目，`*` 可跨越分隔符。
例如 `node_modules` 排除任意深度的同名目录，`*.pyc` 排除任意深度的字节码文件。命中目录时整棵子树被
剪枝；命中文件时跳过该文件。被排除的条目不计入大小、计数，也不算错误。`**` 与前导 `/` 暂不支持，按普通
glob 处理；大小写敏感性跟随平台文件系统。

## 6. 看懂数字

两套口径始终并列保存：

- **逻辑大小**：文件内容的字节数（`st_size`）。
- **分配大小**：实际占用的块数乘以 512（`st_blocks`）；平台不提供时退化为逻辑大小并标记估算。

目录合计 = 自身直属统计 + 所有直接子目录合计。硬链接在一次扫描内按 `(st_dev, st_ino)` 去重，跨扫描
与跨监控目录不去重。被有快照的祖先目录覆盖的监控目录不计入总览合计。估算值以 `≈` 标记，CLI 与 TUI
共用同一套标记逻辑。

定时刷新已实现，历史按 `history.retain` 有界保留（默认 5、最多 20），不做任意时间回看。子树刷新后
受影响的合计是估算值，直到下一次全量扫描。默认不跟随符号链接（根目录本身除外）；开启跟随会改变体积
口径，前后快照不显示增减量。

## 7. 常见任务

**找出占空间最多的文件**：先扫描，再按目录查看 Top-N。

```bash
dirscope scan --all
dirscope report --depth 2 --top 10
```

**批量扫描并限制并发**：

```bash
dirscope scan --all --jobs 2
```

**在脚本里取数据**：所有命令都支持 `--json`，stdout 只有结果。

```bash
dirscope list --json
dirscope status --json
dirscope report /Users/me/datasets --depth 2 --json
```

**按文件数或名称排序查看**：

```bash
dirscope list --sort files
dirscope list --sort name --ascending
```

**界面内完成日常操作**：`a` 添加、`d` 移除、`r`/`R` 刷新、`s` 排序、`i` 详情、`e` 看错误、`?` 看帮助。

## 8. 故障排查

| 现象 | 处理 |
|---|---|
| 受保护目录返回权限错误 | macOS 的 TCC 隐私保护会对 `~/Desktop`、`~/Documents`、`~/Downloads`、`~/Library/Mail` 等提示去系统设置授权；授权后重新扫描。错误可在 `e` 错误列表查看 |
| 缓存损坏，命令报运行时错误 | 加 `--recover-cache` 重建；TUI 遇到同类错误会出现恢复入口。旧库被改名保存到数据目录 |
| 启动 TUI 报 "not a terminal" | TUI 要求 stdout 是终端；非交互场景请使用子命令 |
| 报 `TERM is not set or is dumb` | 设置有效的 `TERM`（不为 `dumb`）后重试 |
| 界面只显示"终端过小" | 把终端调到至少 40 列 × 10 行；推荐 80×24 |
| 扫描中被 Ctrl-C 中断 | 进程以退出码 130 结束，未完成的目录不计入完整快照；重新扫描即可 |
| 目录显示 `missing` | 监控路径已不存在或不可访问；确认挂载或路径后重新扫描 |
| 合计显示 `~` 或 `≈` | 估算值：存在硬链接、重叠监控目录或子树刷新；下一次全量扫描会变精确 |
| 需要定位问题 | 用 `--verbose` 重新执行并查看数据目录的 `logs/dirscope.log` |

病态挂载（NFS 硬挂载、失联网络盘）上的取消可能不生效；界面仍可操作，等待上限 2 秒。

## 9. 已知限制

- APFS 的克隆、透明压缩与本地快照会让分配大小与操作系统的"占用"显示不一致。
- 跨监控目录的硬链接可能被重复计入，相关合计带估算标记；开启 `scan.follow_symlinks` 后，跨监控目录的别名也可能重复计量，因为重叠检测基于添加时的 canonical 路径。
- 扫描不是原子快照：扫描期间的文件变化可能反映在结果里。
- macOS 上 `st_dev` 分不清系统卷与数据卷，不建议监控 `/` 与 `/System`。
- 目录数上百万的树，扫描时进程峰值内存可能到几百 MiB；该读数含干净映射页，不是纯堆占用，见[基准报告](./reviews/2026-12-05-benchmark.md)第 15 章。
- 默认不跟随符号链接（根目录本身除外）；历史只保留有限份数，不支持任意时间回看。

更多行为细节见 [spec.md](./spec.md)（CLI、TUI、配置与口径的规格），评审与实测数据见
[reviews/README.md](./reviews/README.md)。
