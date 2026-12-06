# DirScope 规格说明

| 项 | 内容 |
|---|---|
| 状态 | v0.3 |
| 日期 | 2026-12-05 |
| 对应阶段 | task.md §12 Phase 2 及规格定义 |
| 关联文档 | [requirement.md](./requirement.md)、[decision/](./decision/README.md)、[architecture.md](./architecture.md) |

## 0. 文档定位

本文把 requirement.md 里的需求转成**可验证的规格**：术语与状态定义、存储计量语义、外部行为规格（CLI、TUI、配置、持久化、扫描引擎、错误处理）和测试规格。

- 包含：系统对外可观察的行为与数值口径。
- 不包含：需求的来由（requirement.md、decision/）、决策的理由（decision/）、内部结构与算法（architecture.md、design/）。
- 标注约定：**【经验值】** 是量级判断，需基准验证。写了"已实测"的平台行为是 2026-12-05 在 macOS/APFS 上量出来的，原始数据在 oq.md。

## 1. 术语与状态定义

### 1.1 术语

| 术语 | 英文 | 定义 |
|---|---|---|
| 监控清单 | Watchlist | 用户登记的受监控目录集合，持久化保存 |
| 受监控目录 | Monitored Directory | 清单中的一个条目，有独立配置与扫描状态 |
| 扫描 | Scan | 对一个受监控目录的一次完整遍历，有唯一 ID、起止时间和状态 |
| 快照 | Snapshot | 一次已提交的扫描得到的、该目录下全部子目录的统计集合，只读 |
| 逻辑大小 | Logical Size | 目录及其后代中常规文件的逻辑长度之和 |
| 分配大小 | Allocated Size | 文件系统报告的已分配块之和 |
| 目录合计 | Directory Total | 归属到某目录及其后代的存储量，默认口径为分配大小 |
| 直属占用 | Own Bytes | 目录合计减去其直接子目录合计之和，即落在该目录"散文件"上的量 |
| Top-N 大文件 | Top-N Files | 每个目录按 allocated size 降序、同大小按 name 升序保留的前 N 个直属常规文件，并保存 logical size |
| 错误条目 | Error Entry | 扫描时无法访问的路径及其原因 |
| 估算值 | Estimated | 由推算得出、可能与真实值有偏差的数字 |
| 重叠 | Overlap | 两个受监控目录构成祖先–后代关系 |

### 1.2 扫描状态

存储的状态有七个：

| 状态 | 含义 | 界面上是否有可浏览的数据 |
|---|---|---|
| `never_scanned` | 从未提交过扫描 | 无 |
| `queued` | 已入队，尚未开始 | 旧快照（若有） |
| `running` | 扫描进行中 | 旧快照（若有），并标明是旧数据 |
| `complete` | 正常结束，没有无法访问的条目 | 新快照 |
| `incomplete` | 正常结束，但有无法访问的条目 | 新快照，附错误列表 |
| `failed` | 因致命错误中止（根目录不可访问、I/O 错误等） | 旧快照（若有） |
| `cancelled` | 用户取消 | 旧快照（若有）；随即回到之前的状态 |

状态变迁：

| 起始 | 事件 | 结束 | 对数据的影响 |
|---|---|---|---|
| 任意非 `running` | 入队 | `queued` | 无 |
| `queued` | 开始 | `running` | 无 |
| `running` | 正常结束，没有错误 | `complete` | 提交新快照，替换旧快照 |
| `running` | 正常结束，有无法访问的条目 | `incomplete` | 同上，并附错误列表 |
| `running` | 致命错误 | `failed` | 保留旧快照 |
| `running` | 取消 | 之前的状态 | 保留旧快照 |

另有两个由路径和时间派生的标记，不单独存储：

- **路径不可访问（missing）**：不在扫描中，且路径当前不可访问。保留旧快照并注明扫描时间，不计入总览合计。
- **陈旧（stale）**：上次扫描是 `complete` 或 `incomplete`，且距今超过阈值（默认 24 小时）。

## 2. 存储计量语义规范

### 2.1 三个核心量

- **逻辑大小 L(d)**：d 及其全部后代中常规文件的 `st_size` 之和（按 2.4 去重）。
- **分配大小 A(d)**：同一批文件的 `st_blocks × 512` 之和。平台无法提供分配块数时 A = L，并标记为估算。
- **目录合计 T(d)**：默认取 A(d)，可按显示偏好切换为 L(d)。

对任何目录 d 都必须成立：`T(d) = own(d) + Σ T(c)`，其中 c 取 d 的直接子目录。这条恒等式是聚合逻辑和测试的依据（对应 requirement.md 的 FR-E-04、FR-S-05）。

界面上"占用"默认指分配大小，逻辑大小作为次要信息并列显示。

### 2.2 条目分类与计数

| 条目类型 | 判定 | 计入大小 | 计数 |
|---|---|---|---|
| 常规文件 | 类型为普通文件 | 是 | `files` |
| 子目录 | 类型为目录，排除 `.` 与 `..` | 目录自身 inode 的块计入其直属占用（D-08、ADR-0013）；Linux 实测 8 块，APFS 恒为 0 块 | `dirs` |
| 符号链接 | 类型为符号链接；默认不跟随，开启 `scan.follow_symlinks` 后解析目标 | 目标为文件时计入目标大小；目标为目录时以链接路径生成子树 | `symlinks`（目标目录另计 `dirs`） |
| 其他 | FIFO、socket、设备等 | 否 | `others` |
| 隐藏条目 | 名称以 `.` 开头 | 按上述规则 | 按上述规则 |

每个目录保存四个计数：`direct_files` 与 `direct_dirs` 是直接子项数，`total_files` 与 `total_dirs` 含全部后代（G-18）。

Top-N 候选只取常规文件；目录、符号链接、其他条目与通过符号链接跟随到的目标文件都不进入 Top-N。隐藏条目和排除规则按上表与 §5 的既有语义先生效：被隐藏开关跳过或被排除的条目不参与候选。

### 2.3 文件系统特性处理策略

| 特性 | 默认策略 | 可配置 | 说明 |
|---|---|---|---|
| 隐藏文件 | 计入 | 是（`scan.include_hidden`） | |
| 符号链接 | 不跟随，不计大小，只计数 | 是（`scan.follow_symlinks`，默认 `false`） | 开启后按 `(dev, ino)` 祖先栈检测环；悬空与解析错误记为条目错误；仍遵守 `same_filesystem`；ADR-0022 |
| 硬链接 | `st_nlink > 1` 时按 `(st_dev, st_ino)` 在单次扫描内去重 | 是（`scan.dedupe_hardlinks`） | 见 2.4 |
| 稀疏文件 | 分配大小小于逻辑大小，两者分别报告 | 否 | 已实测：1 GiB 的稀疏文件报告 0 块 |
| 透明压缩 | 分配大小反映压缩后的占用 | 否 | 已实测：系统自带的压缩文件逻辑大小 200,560 字节，占用 20,480 字节 |
| 权限 | 权限不足记为错误条目，结果为 `incomplete` | 否 | macOS 隐私保护（TCC）也走这条路径；已知受保护路径追加授权提示（ADR-0019） |
| 挂载点 | 默认不跨文件系统；挂载点在列表中显示为"挂载点（已跳过）" | 是（`scan.same_filesystem`，每个目录可覆盖） | 比较设备号。macOS 上系统卷与数据卷的设备号相同，见 OQ-16 |
| 特殊文件 | 不计大小 | 否 | 归入 `others` 计数 |
| 克隆（写时复制） | 无法识别，分配大小可能高估 | 否 | 已实测：克隆双方各报告完整的分配量。已知限制 |
| 文件系统本地快照 | 不归属任何现存文件，不统计 | 否 | 已知限制 |

### 2.4 去重与估算

**硬链接去重**

- 只对 `st_nlink > 1` 的文件记录 `(st_dev, st_ino)`；首次出现计入大小，再次出现计入 `hardlink_skipped` 与 `hardlink_skipped_bytes`。
- 去重范围是**单次扫描**。跨扫描、跨受监控目录不去重（A-05）。
- `files` 计数不因去重而减少，它数的是目录项。
- 只记录多链接文件，所以内存开销取决于硬链接的数量，而不是文件总数。
- Top-N 使用独立的 `(dev, ino)` 集合：计量合计的去重不影响候选是否保留。遍历结束后按目录 path 字典序、目录内候选排序顺序去重，保证并行与串行结果相同；去重后某目录可能少于 N，不回补未进入候选的文件（ADR-0020）。

**估算值**（界面带 `≈`，JSON 带 `estimated: true`）

1. 含重叠受监控目录的总览合计
2. 平台不支持分配大小时的分配大小
3. 扫描进度的百分比
4. 受跨受监控目录硬链接影响的合计

**不承诺的事**：分配大小之和不等于操作系统报告的物理占用。差异来源见 2.5。

### 2.5 已知平台限制

这些要写进 README 的 Known limitations：

- APFS 克隆与 btrfs reflink：每个克隆都报告完整的分配量，无法廉价识别，分配大小会高估物理占用（APFS 已实测）。
- APFS 本地快照（Time Machine）占用的空间不归属任何现存文件，不在统计范围内。
- 跨目录、跨受监控目录的硬链接会被重复计入。
- 扫描不是原子的：扫描期间文件系统可能变化，快照是某一时间窗口内的近似。
- macOS 隐私保护会让部分目录返回"不允许访问"，表现为不完整扫描；已知受保护路径会追加授权提示（ADR-0019）。

### 2.6 实测记录

V-01 至 V-06 已于 2026-12-05 在 macOS/APFS 上完成，结论并入 2.2 与 2.3，原始数据在 [oq.md](./oq.md)。Linux 上的对应行为已于 2026-12-05 补测；并发默认值由基准定下，见 [ADR-0015](./decision/0015-bounded-concurrency.md)。
## 3. CLI

命令名统一为 `dirscope`。task.md 列出的 `dirsScope` 视为笔误。

| 命令 | 作用 | 说明 |
|---|---|---|
| `dirscope` | 启动交互式 TUI | 不带子命令时的默认行为 |
| `dirscope add <path>...` | 添加监控目录 | 逐个校验，报告成功与失败；重复条目报错 |
| `dirscope remove <path>` | 移除监控目录 | 默认同时删除其扫描数据；`--keep-data` 保留 |
| `dirscope list` | 列出监控目录 | 复用总览的数据；`--sort=size,name`、`--ascending`、`--json` |
| `dirscope scan [--all 或 <path>...]` | 触发扫描 | 前台执行并打印进度；`--jobs N` 临时覆盖并发度；`--json` 输出结果 |
| `dirscope status` | 查看状态 | 不扫描；输出每个目录的状态、上次扫描时间、是否陈旧 |
| `dirscope check` | 显式执行整库完整性检查 | 同步执行 `quick_check`；通过则文本输出 `cache ok`、`--json` 输出统一信封；失败时用 `--recover-cache` 重建 |
| `dirscope report [<path>]` | 输出占用报告 | 基于已缓存的快照，不触发扫描；含相对上一份快照的增减量；`--depth N` 限制层级；`--top N` 为各报告目录输出 Top-N；`--json` |

全局选项：`--config <file>`、`--data-dir <dir>`、`--no-color`、`--json`、`--quiet`、`--verbose`、`--recover-cache`。

退出码：

| 码 | 含义 |
|---|---|
| 0 | 成功 |
| 1 | 运行时错误（数据目录不可写、缓存损坏且无法重建等） |
| 2 | 用法或配置错误（参数非法、路径不存在、配置解析失败） |
| 3 | 部分失败（扫描有不完整或失败的目录；add 有部分路径失败） |
| 130 | 被 Ctrl-C 中断 |

JSON 约定：顶层带 `schema_version`；`ok` 跟随退出码，非 0 退出码（含部分失败）一律为 `false`，部分失败的明细仍在 `data` 中；大小同时给出整数字节和格式化字符串；估算值带 `estimated: true`；时间用 RFC 3339 UTC。

CLI 与 TUI 必须经过同一个应用服务层，不允许各自实现业务规则。

`report --top N` 在每个报告目录上输出当前快照的 Top-N：JSON 字段名是 `top_files`，每项含 `name`、`allocated_size`、`logical_size`；文本行格式是 `  name  allocated: X  logical: Y`。未传 `--top` 时 JSON 省略 `top_files`，文本不输出 Top-N 行。

## 4. TUI

**总览视图**（示意，80 列）

```
 DirScope - 4 directories - total ~1154.2 GiB - 2.11M files - 132.5k dirs
 ! overlap: /Users/me/Projects contains /Users/me/Projects/Project-A (counted once)

 PATH                          USAGE             CHANGE   FILES     DIRS  STATUS
 /Users/me/datasets            ########## 640.3G +12.4G   812,004   9,412 2h ago
 /Users/me/Projects            ##### 312.4G      -1.2G    1.2M      120k  2h ago
 /Users/me/Projects/Project-A  (180.2G, subset)  +4.1G    640,110    61k   subset
 /Users/me/.cache/huggingface  ### 201.5G        new      95,204    3,102 ! 12 denied
 /Users/me/VMs                 -                 -        -         -     missing

 Scanning Datasets... 412,318 entries   186 MiB/s   00:12   raw/shard_07/
 a add  d remove  r refresh  R refresh all  s sort  i info  ? help  q quit
```

**读图说明**：`~` 表示估算值；`!` 表示警告（重叠或不完整）；`subset` 表示该目录被另一个监控目录包含；`CHANGE` 是相对上一份快照的增减量，首次扫描显示 `new`，没有可比快照时显示 `-`。主列表不含趋势图；详情弹层按 ADR-0021 追加一行文本趋势与首尾差值，打开时读取一次，扫描中不自动刷新。

**目录浏览器视图**（示意，80 列）

```
 Datasets ----------------------------------------------------- incomplete !
 /Users/me/datasets        640.3 GiB allocated   655.1 GiB logical
 812,004 files   9,412 dirs   scanned 2h ago   12 inaccessible
 own files: 41.2 GiB (6.4%)

 NAME                  USAGE               %      FILES     DIRS
 raw                   ############## 521.9 GiB  81.5%  702,110   6,204
 processed             ### 77.10 GiB          12.0%  100,882   3,001
 metadata              0.92 GiB               0.1%    9,012     207
 (own files)           41.20 GiB              6.4%        -        -
 ! shard_09            inaccessible             -        -        -

 Backspace parent  b crumb  r refresh  e errors  s sort  i info  ? help  q overview
```

浏览器中按 `b` 后，头部路径切换为从监控根到当前目录的面包屑；选中级用方括号标出，`h`/`←` 向根、`l`/`→` 向当前目录，`Enter` 跳转，`Esc` 或 `b` 取消。跳转只读取已扫描数据，不触发新的扫描（ADR-0018）。

按 `i` 打开目录详情时，详情弹层列出当前目录的 Top-N：标题行是 `top files: watch root` 或 `top files: <当前 path>`，空列表显示 `no top files`，每行格式为 `  N. name  allocated: X  logical: Y`。从总览打开详情传 watch 根，即空 path，显示为 `watch root`；从浏览器打开详情传浏览器当前 path。详情不新增常驻布局行，也不触发扫描（ADR-0020）。

**键位**

| 按键 | 总览 | 浏览器 |
|---|---|---|
| `↑` `↓` 或 `k` `j` | 移动选择 | 移动选择 |
| `Enter` 或 `→` 或 `l` | 进入监控目录 | 进入子目录 |
| `b` | 无操作 | 进入/退出面包屑选择；选择时 `h`/`←` 向根、`l`/`→` 向当前目录、`Enter` 跳转、`Esc` 取消 |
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

**弹层**：帮助、添加目录（带实时校验）、移除确认、退出确认、排序菜单、错误列表、目录详情、阻断错误。

**尺寸降级**

| 尺寸 | 行为 |
|---|---|
| ≥ 80 列 × 24 行 | 完整布局 |
| 60–79 列 | 完整路径优先，统计列压缩；路径超长时截断 |
| 40–59 列 | 紧凑布局，只留完整路径、占用、百分比 |
| < 40 列或 < 10 行 | 只显示一行"终端过小"，不崩溃、不丢失状态 |

**空状态**：没有监控目录时显示"按 `a` 添加第一个目录"；没有扫描数据时显示"按 `r` 开始扫描"。

## 5. 配置

两个 TOML 文件，都放在配置目录下（默认 `~/.dirscope/`，macOS 与 Linux 相同，ADR-0026）：

- `config.toml`：人工编辑，程序只读不回写，保留注释。
- `watchlist.toml`：由程序维护，人类仍可读、可备份，每个监控目录的覆盖配置也在这里。

`config.toml` 示例与键位说明：

```toml
[scan]
jobs = 0                    # 0 表示使用内置默认值（4 与逻辑核心数的较小者）；1 为串行
include_hidden = true
follow_symlinks = false     # 默认关闭；设为 true 时跟随并检测环
same_filesystem = true
dedupe_hardlinks = true

[exclude]
patterns = []               # 全局排除规则，glob

[refresh]
on_startup = false          # 启动时不自动扫描
schedule = "5m"             # 运行期每 5 分钟扫描一次（never 关闭）

[history]
enabled = true              # 只接受 true，其余值告警并忽略（ADR-0021）
retain = 5                  # 当前快照加四份历史；允许 2 到 20（ADR-0021）

[top_files]
count = 10                  # 每目录保留的 Top-N 数，允许 0 到 100；0 关闭

[display]
size_basis = "allocated"    # allocated 或 logical
units = "binary"            # binary（KiB/MiB/GiB）或 decimal（KB/MB/GB）
precision = 1
relative_time = true
stale_after = "24h"
color = "auto"              # auto、always、never

[storage]
data_dir = "/path/to/data"  # 省略时为 ~/.dirscope
```

| 键 | 默认值 | 说明 |
|---|---|---|
| `scan.jobs` | `0` | 0 表示使用内置默认值，即 4 与逻辑核心数的较小者；1 为串行；大于 64 报错（ADR-0015） |
| `scan.include_hidden` | `true` | 是否计入隐藏条目 |
| `scan.follow_symlinks` | `false` | 接受 `true` 与 `false`；开启会改变体积口径并进入 config digest（ADR-0022） |
| `scan.same_filesystem` | `true`（D-04） | 不跨挂载点 |
| `scan.dedupe_hardlinks` | `true` | 单次扫描内按 inode 去重 |
| `exclude.patterns` | `[]` | 全局排除规则 |
| `refresh.on_startup` | `false` | 启动时不自动扫描 |
| `refresh.schedule` | `"5m"` | 运行期定时扫描间隔；`never` 关闭（ADR-0017） |
| `history.enabled` | `true` | 只接受 `true`；其他值告警并忽略，历史始终生效（ADR-0021） |
| `history.retain` | `5` | 每个目录保留的快照数（当前 + 4 份历史），允许 `2..=20`；越界报错；不进入 config digest（ADR-0021） |
| `top_files.count` | `10` | 每目录保留的 Top-N 数，允许 `0..=100`（0 关闭；100 条约 11 KB/目录、百万目录约 11 GB）；不进入 config digest（ADR-0020） |
| `display.size_basis` | `"allocated"` | 显示口径 |
| `display.units` | `"binary"` | 单位制 |
| `display.precision` | `1` | 小数位数 |
| `display.relative_time` | `true` | 显示"2 小时前"这类相对时间 |
| `display.stale_after` | `"24h"` | 陈旧阈值 |
| `display.color` | `"auto"` | 颜色开关 |
| `storage.data_dir` | `~/.dirscope`（ADR-0026） | 数据库与清单所在目录 |

`watchlist.toml` 示例：

```toml
# 由 DirScope 维护
[[watch]]
id = "0b1c9f2e"
path = "/Users/me/Projects"

[[watch]]
id = "7d3a51aa"
path = "/Users/me/datasets"
[watch.overrides]
exclude = ["raw/tmp"]       # 追加到全局排除规则
same_filesystem = false
```

**排除规则语义**（MVP）

- glob 匹配相对监控目录根的路径；不带斜杠的模式匹配任意层级的同名条目，`*` 可以跨越分隔符（ADR-0012）。例如 `node_modules` 排除任意深度的同名目录，`*.pyc` 排除任意深度的字节码文件。
- 命中目录时整棵子树剪枝；命中文件时跳过该文件。
- `**` 与前导 `/` 的特殊语法暂不支持，按普通 glob 处理。
- 被排除的条目不计入大小与计数，也不算错误。
- 每个目录的 `overrides.exclude` 追加到全局规则之后。
- 扫描元数据记录当时生效的规则摘要，让用户知道快照是"按该配置"得到的。
- 大小写敏感性跟随平台文件系统；具体匹配细节见 design/scanning.md 的"排除规则"一节。

**配置校验**：语法错误或类型不对时拒绝加载，报出文件与行号；未知的键只警告，不失败。

## 6. 持久化需求

**要存的内容**

| 内容 | 存放位置 | 说明 |
|---|---|---|
| 应用配置 | `config.toml` | 人工编辑 |
| 监控清单 | `watchlist.toml` | 程序维护 |
| 扫描元数据 | 数据库 | 起止时间、耗时、状态、总计数、生效配置摘要 |
| 目录统计 | 数据库 | 每个目录一行，不存全量逐文件数据 |
| Top-N 大文件 | 数据库 | 每目录最多 N 条候选，记录 `name`、`allocated_size`、`logical_size`；schema v2 的 `top_files` 表 |
| 错误列表 | 数据库 | 每次扫描最多 1000 条明细，另有完整计数 |
| 当前与上一份快照 | 数据库 | `watch_state.current/previous` 用于主列表增减量，语义不随保留份数变化 |
| 历史快照 | 数据库 | 按 `history.retain` 有界保留（默认 5、最多 20），供详情弹层趋势使用；不做任意时间回看（ADR-0021） |

**一致性要求**

- 扫描结果整体提交：提交成功之前，旧快照一直可用；进程崩溃不会留下半份快照。
- 每个监控目录按 `history.retain` 保留已提交的扫描记录（默认 5、允许 2..=20）；更早的在提交新快照的同一个事务里，先删旧再插新，以便复用释放的页（ADR-0021）。`watch_state.current/previous` 仍记录当前与上一份，只服务主列表 delta。
- schema 带版本号，当前为 v2：有迁移脚本时升级；无法迁移时丢弃数据并降级为"未扫描"，不自动重扫；数据由更新版本的程序创建时拒绝打开并提示，不丢弃。v2 相对 v1 新增 `top_files` 表与 `scans(watch_id, scan_id DESC)` 索引。
- 只向数据目录写入，不在被监控目录内创建任何文件。

**引擎选型**：采用 SQLite 单文件库，理由与备选方案见 [decision/0007-persistence-engine.md](./decision/0007-persistence-engine.md)；表结构、事务与恢复机制见 [design/persistence.md](./design/persistence.md)。

## 7. 扫描引擎行为

**触发源**：TUI 按键、CLI 子命令，以及 TUI 运行期间的定时器（默认 5 分钟，见 ADR-0017）。定时触发与手动触发共用同一队列，已在扫描中的目录会被跳过。

**调度**

- 监控目录之间串行排队（G-13）；单个目录内部使用有界并发。
- 同一个监控目录同一时刻只有一个扫描；两个 DirScope 实例同时扫描同一目录时，后者得到"已在扫描中"。
- 单个目录内部默认 4 个工作线程（与逻辑核心数取小），命令行 `scan --jobs` 与配置 `scan.jobs` 可以覆盖；线程数不影响结果（[ADR-0015](./decision/0015-bounded-concurrency.md)）。

**遍历与聚合**

- 以目录为单位批量读取目录项；每个常规文件取一次不跟随符号链接的 stat。
- 两阶段：遍历阶段产出每个目录的直属统计与父子关系；聚合阶段自底向上求合计。遍历的并发方式不影响聚合结果。
- 逐文件流式扫描，不保留全量逐文件记录；内存中只保留目录级聚合、多链接文件的 inode 集合，以及每目录有界 Top-N 候选与独立的 Top-N inode 集合（ADR-0020）。
- 每个目录的 Top-N 按 allocated size 降序、同大小按 name 升序保留，最多 N 条；目录与符号链接不进入候选。

**提交**

- 扫描期间的结果先进暂存；结束后在单个事务里切换为当前快照，并写入各目录的 Top-N。
- 子树刷新（G-02）：以浏览器当前目录为根重扫，原子替换这部分数据，显式替换该范围的 `top_files`，并沿祖先链更新合计。如果当前位置在重扫后消失，退到最近仍然存在的祖先。
- 每个目录记录自己的扫描时间，子树刷新后祖先的合计里会混有时间点不同的数据，头部显示当前目录自己的扫描时间。

**进度**

- 事件内容：已扫描条目数、已扫描字节数、错误数、已用时、当前路径、估算百分比（可选）。
- 送往界面的频率不超过每秒 20 次。
- 估算百分比只在存在上次快照时提供，并带 `≈`（G-04）。

**取消**

- 协作式：每个条目和每个目录边界检查一次取消信号。
- 发出取消后 1 秒内停止；不提交任何数据。

**错误分类**

| 类别 | 例子 | 处理 |
|---|---|---|
| 文件条目在扫描中消失 | `ENOENT` | 跳过，计入"已消失"，不算错误 |
| 目录在读取前消失 | `ENOENT`、`ENOTDIR` | 该目录记为无法访问，结果为 incomplete |
| 无法访问 | `EACCES`、`EPERM` | 记录错误条目，继续 |
| I/O 问题 | `EIO`、`ETIMEDOUT`、`ENXIO` 等 | 记录错误条目，继续；根目录则 `failed` |
| 资源耗尽 | `EMFILE`、`ENFILE` | 属于引擎缺陷：退避、重试，仍失败则 `failed` |
| 其他 | 未归类的错误码 | 记录错误条目，继续 |

## 8. 错误处理

| 类别 | 例子 | 处理 | 呈现 |
|---|---|---|---|
| 配置错误 | TOML 语法错误、类型不对 | 拒绝加载 | 报出文件与行号；TUI 启动时弹层提示，CLI 退出码 2 |
| 路径校验错误 | 不存在、不是目录、重复 | 拒绝操作 | 添加表单内联提示；CLI 退出码 2 |
| 扫描中的条目错误 | 权限不足、I/O 错误 | 记录并继续 | 状态为 `incomplete`，附错误列表 |
| 扫描致命错误 | 根目录不可访问、数据目录不可写 | 中止 | 状态为 `failed`，保留旧快照 |
| 持久化错误 | 数据库损坏、磁盘满 | 中止提交 | 弹层提示，并提供"重置缓存" |
| 终端问题 | 终端过小 | 降级 | 一行提示 |

原则：任何失败都不能让上一次的有效结果变成误导性数据。

## 9. 测试规格

| 场景（task.md §10） | 测试方法 |
|---|---|
| 目录遍历 | 在临时目录里生成结构已知的树，断言每个目录的计数与大小 |
| 存储计算 | 已知大小的文件断言逻辑大小；分配大小只断言非负且按块对齐（具体值因平台而异） |
| 嵌套目录聚合 | 多层树上对每个目录断言恒等式 `T(d) = own(d) + Σ T(c)` |
| 空目录 | 计数与大小为 0，不报错 |
| 隐藏文件 | `include_hidden` 两种取值下的结果 |
| 符号链接 | 默认四种（指向目录/文件/悬空/循环）均不跟随、不报错；开启后断言目标文件计数、目标目录后代、自环与父子环跳过、兄弟别名不误判、跨设备跳过、悬空记为条目错误、并行与串行一致 |
| 硬链接 | 同一 inode 的两个链接只计一次大小；`files` 计数为 2 |
| Top-N 大文件 | 断言每目录候选有界、按 allocated size 降序与同大小 name 升序排列，并同时保留 logical size；目录与符号链接不进入候选 |
| Top-N 硬链接去重 | 断言 Top-N 去重独立于计量合计；跨目录别名在按目录 path 字典序处理后并行与串行结果相同，去重后允许少于 N |
| 稀疏文件 | 用 `truncate` 生成，断言分配大小小于逻辑大小 |
| 权限错误 | 对子目录 `chmod 000`；断言 `incomplete` 与错误路径；以 root 运行时跳过并标记 |
| 排除规则 | 各类 glob 的命中与剪枝 |
| 缓存一致性 | 提交中断、读写并发、损坏数据 |
| 重叠监控目录 | 祖先与后代同时受监控时，合计只计一次并带估算标记 |
| 中断的扫描 | 中途取消与模拟崩溃，断言旧快照不变 |
| 持久化与恢复 | 写入后重启进程读取，结果一致；schema 版本不符时降级 |
| 快照对比 | 第二次扫描后，增减量等于两份快照之差；首次扫描与路径不可访问时没有增减量 |
| 大目录树性能 | ≥ 10 万条目，分深树、宽目录、大量硬链接三种形态；记录吞吐与峰值内存，并与 `du -s` 对照 |
| TUI | 渲染快照：总览、浏览器、空状态、各尺寸档、扫描中 |
| CLI | 端到端：命令、退出码、JSON 结构；`report --top N` 的 JSON 字段与文本行，未传时省略 |

远端 CI 的自动化门禁仅在 Ubuntu（`ubuntu-latest`）上运行；macOS 作为本地开发与支持平台，不要求远端 CI 覆盖。与平台相关的测试按操作系统和是否 root 决定跳过，并明确标记原因。全部测试使用临时目录与生成的文件，不触碰真实用户数据。
