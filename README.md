# DirScope

DirScope 是一个离线运行的目录存储占用查看器：监控若干目录，扫描它们的存储占用，
在终端里查看总览与目录浏览器。它对被监控目录**只读**：不会删除、移动或修改任何用户文件。

版本变化见 [CHANGELOG.md](./CHANGELOG.md)。

## 从源码安装

运行要求：Rust 1.100.1（见 `rust-toolchain.toml`）、C 编译器（macOS 上是 Xcode 命令行工具的 Apple clang，Linux 上是 GCC）、至少 80×24 的终端。程序离线运行，不需要账户或网络。macOS 与 Linux 都能构建。Linux 是"能构建、自动化测试通过"的支持级别（验证机是单核）：没有做过性能基准，也没有在真实终端里手测；格式检查、lint、全部测试于 2026-12-05 通过。

```bash
git clone https://github.com/FGBraKing/DirScope.git
cd DirScope
git checkout v0.2.3
cargo build --release
./target/release/dirscope --help
```

可执行文件在 `target/release/dirscope`；也可以把该目录加入 `PATH`，或执行 `cargo install --path .`。仓库内的 `Cargo.lock` 已提交，构建使用锁定的依赖版本。

## 快速开始

```bash
# 添加一个监控目录
dirscope add ~/Projects

# 列出监控目录
dirscope list

# 扫描全部监控目录
dirscope scan --all

# 启动终端界面
dirscope
```

首次运行会在 `~/.dirscope/` 创建配置与数据（macOS 与 Linux 相同，ADR-0026）：`config.toml`、`watchlist.toml`、`dirscope.db` 以及 `locks/`、`logs/` 都在这个目录。

可以用 `--config <file>` 与 `--data-dir <dir>` 覆盖。只传 `--data-dir <dir>` 时，清单与配置也放在该目录下（`watchlist.toml`、可选的 `config.toml`），适合把一次运行完全隔离出来，例如做基准或试用。

旧默认目录里的数据不会自动迁移；如需沿用，请手工复制到 `~/.dirscope/`，或用上面的选项指向原位置。

## CLI 用法

| 命令 | 说明 |
|---|---|
| `dirscope add <path>...` | 添加一个或多个监控目录 |
| `dirscope remove <path> [--keep-data]` | 移除监控目录；默认同时删除其扫描缓存 |
| `dirscope list [--json] [--sort <field>] [--ascending]` | 列出监控目录与占用；可按字段排序 |
| `dirscope scan <path>... \| --all [--jobs N]` | 扫描指定目录或全部；路径与 `--all` 必须二选一 |
| `dirscope status` | 显示状态（与 `list` 相同） |
| `dirscope report [<path>] [--depth N] [--top N]` | 生成按深度截断的目录报告；`--top N` 附每目录 Top-N 大文件 |

全局选项：`--config`、`--data-dir`、`--json`、`--no-color`、`--quiet`、`--verbose`、`--recover-cache`。

`--verbose` 把文件日志开到 DEBUG 级（默认 INFO），日志写在数据目录的 `logs/dirscope.log`；文件达到 10 MiB 时轮转为 `dirscope.log.1`，只保留一份备份。`--recover-cache` 在数据库损坏时把旧文件改名保存到数据目录，再重建缓存；TUI 启动时遇到同类错误会出现恢复入口。被 Ctrl-C 中断时进程以退出码 130 结束，并在标准错误提示该退出码（`--json` 时在标准输出给出失败信封）；TUI 退出后会在终端恢复时打印实际退出码。

JSON 输出使用统一信封：`schema_version`、`command`、`ok`、`data` 或 `error`、`warnings`。
大小同时给字节数与 `_human` 后缀的格式化字符串。进度与告警走标准错误，标准输出只有结果。

退出码：`0` 成功，`1` 运行时错误，`2` 用法或配置错误，`3` 部分失败，`130` Ctrl-C。

## 键位

| 按键 | 总览 | 浏览器 |
|---|---|---|
| `↑`/`↓`、`k`/`j` | 移动选择 | 移动选择 |
| `Enter`、`→`、`l` | 进入监控目录 | 进入子目录 |
| `b` | 无操作 | 进入/退出面包屑选择；选择时 `h`/`←` 向根、`l`/`→` 向当前目录、`Enter` 跳转、`Esc` 取消 |
| `←`、`h`、`Backspace` | 无操作 | 返回父目录；在根目录时返回总览 |
| `Esc` | 关闭弹层 | 关闭弹层；没有弹层时返回总览 |
| `r` | 全量刷新选中目录 | 刷新当前子树 |
| `R` | 刷新全部 | 全量刷新所属目录 |
| `a` | 添加目录 | 添加目录 |
| `d` | 移除选中目录 | 移除所属目录 |
| `s` | 排序菜单 | 排序菜单 |
| `i` | 目录详情 | 目录详情 |
| `e` | 错误列表 | 错误列表 |
| `?` | 帮助 | 帮助 |
| `q`、Ctrl-C | 退出 | 返回总览，再按退出 |

终端小于 40 列或 10 行时只显示一行降级提示，不渲染列表。

## 配置

`config.toml` 由人工编辑，程序只读不回写；`watchlist.toml` 由程序维护，带文件头注释。
配置默认值与全部键位见 `docs/spec.md` 第 5 章。常用项：

```toml
[scan]
jobs = 0                    # 0 表示默认：4 与 CPU 核心数的较小者；1 为串行
include_hidden = true
follow_symlinks = false        # 设为 true 时跟随符号链接并检测路径环
same_filesystem = true

[refresh]
schedule = "5m"             # never 关闭定时刷新

[history]
enabled = true
retain = 5                  # 当前快照加四份历史；允许 2..=20

[top_files]
count = 10                  # 每目录保留的 Top-N 数；允许 0..=100（0 关闭）

[display]
size_basis = "allocated"    # 或 logical
units = "binary"            # 或 decimal
precision = 1
stale_after = "24h"
color = "auto"              # auto / always / never
```

未知键只告警，不阻止启动。`scan.follow_symlinks` 接受 `true` 与 `false`，默认 `false`；
`refresh.schedule` 接受 `never` 或正时间段，默认 `5m`；`history.enabled` 只接受 `true`，`retain` 允许 `2..=20`；
`top_files.count` 允许 `0..=100`（0 关闭）。

## 计量说明

两套口径始终并列保存：

- **逻辑大小**：文件内容的字节数（`st_size`）。
- **分配大小**：实际占用的块数乘以 512（`st_blocks`），平台不提供时退化为逻辑大小并标记估算。

目录的合计等于自身直属统计加所有直接子目录的合计。硬链接在一次扫描内按
`(st_dev, st_ino)` 去重，跨扫描与跨监控目录不去重。被有快照的祖先目录覆盖的
监控目录不计入总览合计。估算值以 `≈` 标记，界面与命令行共用一套标记逻辑。

## 已知限制

- APFS 的克隆、透明压缩与本地快照会让分配大小与操作系统的"占用"显示不一致。
- 跨监控目录的硬链接可能被重复计入，相关合计带估算标记。开启 `scan.follow_symlinks` 后，跨监控目录的别名也可能重复计量，因为重叠检测基于添加时的 canonical 路径。
- 扫描不是原子快照：扫描期间的文件变化可能反映在结果里。
- macOS 隐私保护（TCC）会让受保护目录返回权限错误；对 `~/Desktop`、`~/Documents`、`~/Downloads`、`~/Library/Mail` 等已知路径，DirScope 会提示去系统设置授权。
- macOS 上 `st_dev` 分不清系统卷与数据卷，不建议监控 `/` 与 `/System`。
- 病态挂载（NFS 硬挂载、失联网络盘）上的取消可能不生效；界面仍可操作，等待上限 2 秒。
- 目录数上百万的树，扫描时进程峰值内存可能到几百 MiB；该读数含干净映射页，不是纯堆占用，见[基准报告](docs/reviews/2026-12-05-benchmark.md)第 15 章。
- 子树刷新后受影响的合计是估算值，直到下一次全量扫描。
- 默认不跟随符号链接（根目录本身除外）；开启跟随会改变体积口径，前后快照不显示增减量。定时刷新已实现；历史按 `history.retain` 有界保留（默认 5、最多 20），不做任意时间回看。

## 测试

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node scripts/check-docs.mjs
```

界面快照可用 `UPDATE_SNAPSHOTS=1 cargo test -p dirscope-tui` 更新，更新后应逐个查看差异。
平台不支持的用例会跳过并输出原因，不会静默通过。

## 参与贡献

问题报告、文档改进与代码补丁均欢迎，约定见 [CONTRIBUTING.md](./CONTRIBUTING.md)。
开发流程、质量门禁与产品文档索引见 [docs/README.md](./docs/README.md)。

## 许可证

本项目采用 [Apache License 2.0](./LICENSE) 开源，归属信息见 [NOTICE](./NOTICE)。
