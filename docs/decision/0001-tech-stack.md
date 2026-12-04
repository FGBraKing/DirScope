# ADR-0001：技术栈选型

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-05） |
| 决策 | 采用 Rust + Ratatui 实现 DirScope |
| 关联 | 需求决策 D-01；[ADR-0002](./0002-target-platforms.md)（目标平台）；[ADR-0005](./0005-crate-layout.md)（crate 结构） |

## 背景

DirScope 是本地优先的终端工具。task.md 把"轻量"和"数十万到百万级文件"写成产品原则与硬性场景，并要求无运行时依赖、可离线运行。选型需要同时满足：低内存的流式扫描、对文件系统元数据（分配块数、硬链接标识、设备号）的完整访问、信息密度高的 TUI，以及单文件分发。

选型方法：从产品原则出发定出八个评判维度并赋权，对三个候选各打 1 到 5 分，加权求和，再做敏感性分析。权重是提议值；敏感性分析说明了结论在什么条件下会反转。

### 本机环境就绪度（2026-12-05 实测）

2026-12-05 实测：

| 工具链 | 状态 |
|---|---|
| Rust | 已安装：rustup 管理，工具链 1.99.0 与 1.100.1（stable），位于 `$HOME/.cargo/bin/`。满足 Ratatui 的最低版本 1.88 |
| Go | 未安装，需要 `brew install go` |
| Python | uv 下已有 CPython 3.13.18 与 3.15.2 |
| Node | 26.8.2 |


GUI 启动的 Agent 拿不到 shell PATH：调用 cargo、rustc 必须写绝对路径 `$HOME/.cargo/bin/`，这条约束记在 development/quality-gates.md。

## 决策

采用方案 A：Rust + Ratatui。理由按重要性排列：

1. task.md 把"轻量"和"百万级文件"写成了产品原则与硬性场景，性能与内存合计占 35% 权重，A 在这两项都是满分。
2. 计量语义是这个产品的正确性核心（硬链接去重、分配大小、不完整标注）。强类型把状态机和规则约束在编译期，长期维护最稳。
3. 分发形态最好：单个体积小的可执行文件，没有运行时依赖。
4. 本机已装 rustc 1.99，满足 Ratatui 的最低版本要求，没有额外的环境成本。

## 备选方案

### 候选方案

#### 方案 A：Rust + Ratatui

| 层 | 选型 |
|---|---|
| 语言与运行时 | Rust，无 GC，零运行时开销 |
| TUI | Ratatui 0.30.x，Crossterm 后端 |
| 文件系统 | 标准库 `symlink_metadata` 配合 `MetadataExt`（`blocks`、`nlink`、`ino`、`dev`）；需要更高吞吐时用 rustix 或 nix 做目录句柄相对的 `fstatat` |
| 并发 | `std::thread::scope` 加通道组成有界工作池；也可以直接用 jwalk |
| CLI | clap（derive） |
| 配置 | serde 加 toml |
| 持久化 | rusqlite（bundled，构建时需要 C 编译器），或纯 Rust 的 redb |
| 测试与基准 | 内置测试框架、tempfile、criterion；Ratatui 的 TestBackend 做渲染快照 |

**优势**

- 性能与内存三者最优；逐条目处理可以做到不分配堆内存。
- 对系统调用的控制最细，适合实现有界并发与流式聚合。
- 单个体积小的可执行文件【经验值】。
- 类型系统适合表达扫描状态机和计量规则，重构安全。

**风险**

- 开发周期最长，编译时间明显长于 Go。
- 交叉编译到其他平台需要额外工具（cargo-zigbuild、cross）；rusqlite bundled 还需要对应的 C 编译器。
- Ratatui 仍是 0.x：0.29 到 0.30 有较大重构，小版本升级可能带来破坏性变更。

#### 方案 B：Go + Bubble Tea

| 层 | 选型 |
|---|---|
| 语言与运行时 | Go，有 GC，运行时自带并发 |
| TUI | Bubble Tea v2，加 Lip Gloss 与 Bubbles（v2 于 2026-02 发布） |
| 文件系统 | `os.Lstat` 配合 `FileInfo.Sys()` 取 `Stat_t`，或 x/sys/unix 的 `Fstatat`；`File.ReadDir` 分批读目录 |
| 并发 | goroutine，用 errgroup 限制并发数 |
| CLI | cobra，或标准库 flag |
| 配置 | encoding/json，或 TOML 库 |
| 持久化 | modernc.org/sqlite（纯 Go，无 cgo），或 mattn/go-sqlite3（cgo） |
| 测试与基准 | 内置 testing 与 benchmark、benchstat、testscript |

**优势**

- 开发最快：语言简单，并发是原生的，编译在秒级。
- 交叉编译只需指定目标平台，产物是静态单文件。
- 扫描负载以系统调用为主时，性能与 Rust 同量级。

**风险**

- Bubble Tea v2 刚发布，周边组件和示例处于 v1 到 v2 的迁移期；稳定性需要在动手前确认。
- GC 使内存占用高于 Rust，需要留意逐条目的分配。
- 本机没有安装 Go。

#### 方案 C：Python + Textual

| 层 | 选型 |
|---|---|
| 语言与运行时 | Python（uv 管理） |
| TUI | Textual（内置 DataTable、Tree、Workers） |
| 文件系统 | `os.scandir` 配合 `DirEntry.stat(follow_symlinks=False)`，直接带 `st_blocks`、`st_nlink`、`st_ino` |
| 并发 | ThreadPoolExecutor（系统调用期间释放 GIL） |
| CLI | argparse 或 typer |
| 配置 | tomllib 加 pydantic |
| 持久化 | 标准库 sqlite3 |
| 测试与基准 | pytest、pytest-benchmark；Textual 的 `run_test` 做界面测试 |

**优势**

- 原型速度最快，文件系统信息开箱即用。
- 自带高级组件（可虚拟化的 DataTable、Tree），界面开发量最小。
- 与现有的 uv 工作流一致，测试设施成熟。

**风险**

- 每个条目的解释器开销最高；暖缓存下吞吐明显低于编译型实现【经验值】。
- Textual 运行时较重，依赖树庞大，启动慢、常驻内存高。
- 分发最弱：要靠 PyInstaller 或 Nuitka 之类的打包，产物大、启动慢，难以满足"单个可执行文件、轻量"。
- 动态类型，计量逻辑的正确性要靠类型检查和测试兜底。
- 完整效果需要支持真彩色的现代终端。

### 快速排除的其他选项

- **Node / TypeScript（Ink）**：本机有 Node 26 工具链，所以认真考虑过。Node 的 `fs.Stats` 在类 Unix 上带 `blocks`，技术上可行；但扫描循环的解释器开销与 Python 同级，单文件可执行产物的体积更大【经验值】，Ink 的 React 风格也不适合高信息密度的表格。相对 Python 没有决定性优势，不进入正式比较。
- **C / C++ / Zig**：性能与 Rust 相当；C 与 C++ 牺牲内存安全，Zig 的 TUI 生态还不成熟，对本项目没有额外收益。

## 决策依据

### 评判维度与权重

| 维度 | 权重 | 依据 |
|---|---|---|
| 运行时性能 | 20% | 原则"轻量"；场景"数十万到百万级文件" |
| 内存占用 | 15% | 同上；要求"内存高效的聚合" |
| 文件系统 API 能力 | 15% | 分配大小、硬链接识别、设备号、批量读目录 |
| 跨平台支持 | 10% | "如果支持，需验证跨平台兼容" |
| 打包与分发 | 10% | 单机本地工具，要求无运行时依赖 |
| 开发复杂度 | 10% | 迭代速度、并发模型、调试 |
| 长期可维护性 | 10% | "正确、简单、可维护优先于功能数量" |
| TUI 框架适配度 | 10% | 信息密度、虚拟化列表、后台任务、小终端 |

### 评分矩阵

| 维度 | 权重 | A：Rust | B：Go | C：Python |
|---|---|---|---|---|
| 运行时性能 | 20% | 5 | 4 | 2 |
| 内存占用 | 15% | 5 | 4 | 2 |
| 文件系统 API 能力 | 15% | 5 | 5 | 4 |
| 跨平台支持 | 10% | 4 | 5 | 4 |
| 打包与分发 | 10% | 5 | 5 | 2 |
| 开发复杂度 | 10% | 2 | 4 | 3 |
| 长期可维护性 | 10% | 5 | 4 | 3 |
| TUI 框架适配度 | 10% | 5 | 4 | 4 |
| **加权总分** | 100% | **4.60** | **4.35** | **2.90** |

打分依据：

- **运行时性能**：A 与 B 都是编译型，扫描以系统调用为主时同一量级，B 有少量 GC 开销；C 的每条目解释器开销最高。
- **内存占用**：A 无 GC、可做到逐条目零堆分配；B 受 GC 影响；C 的对象开销最大。
- **文件系统 API**：A 的标准库 `MetadataExt` 已提供所需字段，rustix/nix 只是性能优化项；B 与 A 同样完整；C 所需字段开箱即用，但控制不了目录读取批大小这类底层细节。
- **跨平台**：B 设置目标平台即可交叉编译；A 与 C 都能做到三个桌面平台，但交叉构建要多花功夫。
- **打包与分发**：A 与 B 都是单个静态可执行文件；C 需要打包运行时。
- **开发复杂度**：B 最省事；C 原型阶段最快，但交付阶段要补打包、启动速度和类型检查，综合给 3；A 最慢。
- **长期可维护性**：A 的编译期约束最适合计量规则和状态机这类正确性核心（前提是维护者熟悉 Rust）；B 语言简单、向后兼容承诺强，但框架刚出大版本；C 靠类型检查和测试兜底。
- **TUI 框架**：A 的信息密度和小终端控制力最好，带 TestBackend；B 的 Elm 架构很高效，但高密度表格要自己组合；C 的组件最丰富、自适应布局最省心，但运行时最重。

### 关键需求逐项对照

| 关键需求 | A：Rust | B：Go | C：Python |
|---|---|---|---|
| 分配大小（`st_blocks`） | 标准库 `MetadataExt` | `FileInfo.Sys()` | `os.stat` 自带 |
| 硬链接去重（`dev`、`ino`、`nlink`） | 同上 | 同上 | 自带 |
| 百万级文件的扫描与内存 | 最优 | 优，需留意分配 | 弱 |
| 后台扫描且界面不阻塞 | 线程加通道 | goroutine 加 `tea.Cmd` | worker 线程 |
| 取消 | 取消令牌 | `context.Context` | `threading.Event` |
| 大列表虚拟化 | Table 与 List 的 state 只渲染可见行 | viewport / list | DataTable / Tree |
| 小终端与尺寸变化 | 手动布局，控制力最强 | `WindowSizeMsg` | 自适应布局 |
| 界面渲染测试 | TestBackend 快照 | teatest 与黄金文件 | `run_test` 加快照 |
| SQLite | rusqlite（需 C 编译器）或 redb | 纯 Go 驱动 | 标准库 |
| JSON 输出 | serde_json | encoding/json | json |
| 单文件分发 | 是 | 是 | 需打包，体积大 |

### 敏感性分析

- 基准权重下：A 4.60 > B 4.35 > C 2.90。
- 如果把"开发复杂度"的权重提到 25%，性能与内存各降到 10%：B 4.35 > A 4.15，结论反转。
- 如果要求 macOS、Linux、Windows 同时支持并以交叉编译为主：B 的优势扩大。
- 如果最看重分发体积与常驻内存：A 的优势扩大。
- C 在任何合理的权重下都排第三，除非只在自己机器上用 uv 运行、不分发。

## 后果

- 正面：性能与内存三者最优；单个体积小的可执行文件；类型系统把状态机和计量规则约束在编译期。
- 代价：开发周期最长，编译时间明显长于 Go；交叉编译到其他平台需要额外工具；rusqlite（bundled）在构建时需要 C 编译器。
- 约束：Ratatui 仍是 0.x，小版本升级可能带来破坏性变更，所以渲染层必须与业务层隔离（见 [ADR-0005](./0005-crate-layout.md)）。

### 重新评估的条件

出现下列情况时应重新评估本决策，届时改选方案 B：

- 你更熟悉 Go，或者希望最快拿出可用版本。
- 需要同时面向 macOS、Linux、Windows，并以交叉编译为主。
- 不愿承担 Rust 的学习与编译时间成本。

方案 C 只在以下情况适用： 只在自己的机器上通过 uv 运行、关注的目录规模在十万条目以内、不打算分发。这时它的开发效率优势可以盖过性能与分发的劣势。

## 参考资料

- Ratatui：[crates.io](https://crates.io/crates/ratatui)、[GitHub releases](https://github.com/ratatui/ratatui/releases)
- Bubble Tea：[GitHub](https://github.com/charmbracelet/bubbletea)、[Charm v2 发布说明](https://charm.land/blog/v2)
- Textual：[GitHub releases](https://github.com/Textualize/textual/releases)、[PyPI](https://pypi.org/project/textual/)
