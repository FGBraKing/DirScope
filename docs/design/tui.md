# 详细设计：TUI

| 项 | 内容 |
|---|---|
| 对应需求 | FR-T-01 至 FR-T-10、FR-O 系列、FR-E 系列、NFR-U 系列、NFR-P-01 至 NFR-P-03 |
| 关联规格 | spec.md 第 4 章（布局、键位、尺寸降级是这里的硬性输入） |
| 关联决策 | [ADR-0020](../decision/0020-top-n-files.md)、[ADR-0021](../decision/0021-history-snapshots-and-trend.md) |
| 位置 | `crates/tui/src/` |

## 1. 结构

| 文件 | 内容 |
|---|---|
| `lib.rs` | `run`：终端的初始化、事件循环、恢复 |
| `app.rs` | 应用状态与事件处理 |
| `event.rs` | `UiEvent` 定义与输入线程 |
| `keys.rs` | 键位表与键位路由 |
| `theme.rs` | 颜色主题；处理 `NO_COLOR` 与 `display.color` |
| `strings.rs` | 全部界面文案，集中管理 |
| `widgets/list_view.rs` | 虚拟化列表 |
| `widgets/text_input.rs` | 单行文本输入 |
| `widgets/overlay.rs` | 弹层容器与各弹层的内容 |
| `widgets/progress.rs` | 进度行 |
| `widgets/mod.rs` | 组件模块入口 |
| `render.rs` | 总览、浏览器与全部弹层的渲染实现（不按视图拆分文件） |

## 2. 线程与事件循环

三个线程把事件送进同一个通道，主线程是唯一的消费者：

| 线程 | 发送的事件 |
|---|---|
| 输入线程 | 按键、粘贴、尺寸变化；每秒一次 `Tick` |
| 扫描调度线程（在 service 里） | `Scan` |
| 主线程自己 | 处理过程中产生的错误 |

```rust
pub enum UiEvent {
    Key(KeyEvent),
    Paste(String),
    Resize(u16, u16),
    Tick,
    Scan(ScanEvent),
}
```

```
loop {
    event = 通道接收，阻塞
    app.handle(event)
    只要通道里还有事件就取出来处理    合并积压的事件，只重绘一次
    若 app 标记了需要重绘：绘制
    若 app 标记了退出：跳出循环
}
```

- 输入线程用 `event::poll` 带 1 秒超时等待：有事件就读取并转发；超时就发 `Tick`。
- 界面状态只在主线程修改。输入线程与调度线程只发事件，从不触碰状态，所以界面状态不需要锁。
- 进度事件每秒最多 20 次，`Tick` 每秒 1 次，所以重绘频率上限约 20 次。空闲时如果文本没有变化就跳过重绘。

## 3. 状态

```rust
pub struct App {
    service: AppService,
    screen: Screen,
    overlay: Option<Overlay>,
    overview: OverviewState,
    explorer: Option<ExplorerState>,
    now: Timestamp,          // 由最近的 Tick 更新
    dirty: bool,
    quit: bool,
}

pub enum Screen { Overview, Explorer }

pub enum Overlay {
    Help,
    AddPath(AddForm),
    ConfirmRemove(WatchId),
    ConfirmQuit,
    SortMenu(SortTarget),
    ErrorList(ErrorListState),
    Details(Box<WatchDetails>),
    Fatal(String),
}
```

| 状态 | 缓存的内容 |
|---|---|
| `OverviewState` | `OverviewModel`、当前排序、列表的光标与滚动位置 |
| `ExplorerState` | 监控目录、当前路径、当前排序、列表位置、面包屑选择，以及访问过的各个路径的 `DirViewModel`；其中含当前目录 Top-N |

浏览器里每个访问过的路径都缓存它的视图模型，直到收到该监控目录的"已提交"事件，届时整个缓存作废并重新读取当前路径。返回父目录只是把当前路径截掉最后一段，不需要显式的导航栈。面包屑层级由当前路径按 `/` 切分得出；按 `b` 进入选择态，`Esc` 或 `b` 取消，`Enter` 跳转，不额外缓存路径链。

## 4. 键位路由

按顺序判断，命中即止：

1. 终端过小：只响应 `q` 与 Ctrl-C。
2. 有弹层打开：交给弹层。弹层不认识的键也被吃掉，不会落到下面的视图。
3. 全局键：`?` 打开帮助，Ctrl-C 进入退出流程。
4. 当前视图的键位（下表）。

`Esc` 先关弹层；没有弹层时，浏览器里返回总览。

| 按键 | 总览 | 浏览器 |
|---|---|---|
| `↑` `↓` 或 `k` `j` | 移动选择 | 移动选择 |
| `PgUp` `PgDn` | 翻页 | 翻页 |
| `Home` `End` | 跳到首尾 | 跳到首尾 |
| `Enter` 或 `→` 或 `l` | 进入监控目录 | 进入子目录 |
| `b` | 无操作 | 进入/退出面包屑选择；选择时 `h`/`←` 向根、`l`/`→` 向当前目录、`Enter` 跳转、`Esc` 取消 |
| `Backspace` 或 `←` 或 `h` | 无操作 | 返回父目录；已在根目录时返回总览 |
| `Esc` | 关闭弹层 | 关闭弹层；没有弹层时返回总览 |
| `r` | 刷新选中的监控目录（全量） | 刷新当前目录（子树） |
| `R` | 刷新全部 | 刷新所属监控目录（全量） |
| `a` | 打开添加弹层 | 同左 |
| `d` | 打开移除确认 | 移除所属的监控目录，打开确认 |
| `s` | 打开排序菜单 | 同左 |
| `i` | 打开目录详情，Top-N 取 watch 根 | 打开目录详情，Top-N 取当前 path |
| `e` | 打开错误列表 | 同左 |
| `?` | 打开帮助 | 同左 |
| `q` | 进入退出流程 | 返回总览 |
| Ctrl-C | 进入退出流程 | 进入退出流程 |

排序菜单里用上下选择、`Enter` 确认、`Esc` 取消。切换排序只对已经加载的行做本地重排，不再请求服务。

## 5. 视图布局

**总览**，从上到下：

| 区块 | 内容 | 高度 |
|---|---|---|
| 标题 | 应用名、监控目录数、合计（带估算标记）、文件与目录总数 | 1 行 |
| 提示 | 重叠、不完整、估算的说明 | 0 到 3 行，按需 |
| 列表 | 名称、路径、占用、增减量、文件数、目录数、状态 | 剩余全部 |
| 状态行 | 有扫描时显示进度；否则显示选中项的完整路径 | 1 行 |
| 帮助 | 键位提示 | 1 行 |

**浏览器**，从上到下：

| 区块 | 内容 | 高度 |
|---|---|---|
| 头部 | 路径或可选择的面包屑、状态标记；合计与逻辑大小；计数、扫描时间、不可访问数；直属占用 | 4 行 |
| 列表 | 名称、占用、占父目录比例、文件数、目录数 | 剩余全部 |
| 状态行 | 有扫描时显示进度；否则显示选中项的完整路径 | 1 行 |
| 帮助 | 键位提示 | 1 行 |

Top-N 只在 `i` 打开的目录详情弹层里显示，浏览器与总览不新增常驻布局行。

列宽按可用宽度分配：总览行首是监控目录的完整路径，所有行共用一个路径列宽以保持统计列对齐，超长路径按 Unicode 宽度截断；占用、增减量、文件数、目录数右对齐、定宽；状态列占剩余宽度。浏览器的列表仍用名称。显示宽度按 Unicode 宽度计算，中日韩字符按两列计。

尺寸降级的四档见 spec.md 第 4 章。

## 6. 虚拟化列表（widgets/list_view.rs）

```rust
pub struct ListView { pub cursor: usize, pub offset: usize }

impl ListView {
    pub fn visible_range(&self, len: usize, height: usize) -> (usize, usize);
    pub fn move_to(&mut self, idx: usize, len: usize, height: usize);
    pub fn move_page(&mut self, dir: Direction, len: usize, height: usize);
}
```

只渲染 `[offset, offset + height)` 范围内的行。行数据来自视图模型里已经排序的切片。光标移动时调整 `offset`，保证光标可见。单层有几十万个子目录时，渲染的工作量仍然只与屏幕高度有关。

## 7. 弹层（render.rs 的弹层渲染）

| 弹层 | 内容 | 按键 |
|---|---|---|
| 帮助 | 按上下文分组：当前视图的键位与全局键位 | 任意键关闭 |
| 添加目录 | 文本输入框；实时校验结果；确认与取消的提示 | `Enter` 确认，`Esc` 取消，编辑键见第 9 节 |
| 移除确认 | 路径；提示将同时删除它的扫描数据 | `y` 确认，`n` 或 `Esc` 取消 |
| 退出确认 | 扫描进行中，退出会丢弃未完成的结果 | `y` 确认，`n` 或 `Esc` 取消 |
| 排序菜单 | 当前视图可用的排序项，标出当前项 | 上下选择，`Enter` 确认，`Esc` 取消 |
| 错误列表 | 最近一次扫描的错误明细，按类型汇总后分页列出 | `PgUp` `PgDn`，`Esc` 关闭 |
| 目录详情 | 路径、规范路径、生效的覆盖配置、上次扫描的起止与耗时、状态、错误数、配置摘要、当前目录 Top-N，以及有界历史的文本趋势与首尾差值（ADR-0021） | `Esc` 关闭 |
| 阻断错误 | 配置或数据库损坏的说明与建议操作；数据库损坏时提供"重置缓存" | 按弹层内的提示 |

目录详情的 Top-N 文案集中在 `strings.rs`：标题行是 `top files: watch root` 或 `top files: <当前 path>`；空列表显示 `no top files`；每行按 `  N. name  allocated: X  logical: Y` 输出，宽度不足时整行截断。总览传空 path，浏览器传当前 path，都由 `watch_details(id, path)` 读取（ADR-0020）。

趋势紧接在当前/上一份快照行之后，只有一行：`trend: <sparkline>  change: <差值>`。文案与块字符 `▁▂▃▄▅▆▇█` 都在 `strings.rs`。`WatchDetails.history`（新→旧）先反转成时间正序，再按 `display.size_basis` 选 allocated 或 logical 大小线性归一化到块字符；差值复用 `Delta` 与 `format_size`，取 oldest→newest 并带正负号。历史不足两份时 `trend: -` 与 `change: new`；首尾 `config_digest` 不同时 `change: -`，不显示数字。主列表不增加这一行，CLI 输出也不变（ADR-0021）。

弹层数据在打开时由 `watch_details` 一次性取得；`UiEvent::Scan` 只刷新总览与浏览器缓存，`Tick` 只更新相对时间基准，都不重取 `Overlay::Details`。因此扫描中趋势保持打开瞬间的值，不随新快照跳动。

## 8. 进度与状态行

- 进度行的内容：监控目录名、已扫描条目数、字节数、错误数、可选的 `≈NN%`、当前路径（尾部截断）。数据来自最近一次进度事件；速率不显示。
- 扫描中，这个监控目录的行显示"扫描中"并保留旧数据。排序不随进度变化。
- 退出流程：有扫描在进行时，按 `q` 或 Ctrl-C 打开退出确认；没有扫描时直接退出。确认后调用 `shutdown`，等待至多 2 秒；超时强制返回，终端留在可恢复状态（OQ-21）。终端恢复后由 CLI 入口打印 `dirscope: exit code N`，让手测能直接看到实际退出码。

失联目录的行保留最后一份快照的数字，同时显示 `path unavailable` 与 `last snapshot`；它不参与合计（OQ-17）。浏览器头部对含局部刷新的合计显示 `includes partial refresh`，与 `≈` 并存（OQ-18）。浏览器列表用 `empty` 与 `no access` 分开表示空目录和权限不足（OQ-19）。

## 9. 添加目录表单

`TextInput` 是自己实现的单行输入，支持：UTF-8 字符输入、左右移动、`Home` `End`、退格与删除、粘贴。

- 内容每变一次就调用 `check_path`。它只做规范化与文件系统校验，不写清单。
- 校验结果显示在输入框下方：可用、不存在、不是目录、不可读、重复（不允许添加）、重叠（允许添加，只提示）、是符号链接（允许）。
- `Enter` 时调用 `add_watch`。成功后关闭弹层并刷新总览；失败原因内联显示。

## 10. 渲染与主题

- 主题包含五种角色：普通文本、选中行、标题、警告、估算值。选中行用背景色，警告与估算值用符号加颜色：`!` 与 `≈`。没有颜色时符号仍然有效。
- 默认使用 256 色。`display.color` 为 `never`，或设置了 `NO_COLOR` 环境变量时，全部使用终端默认色。
- 不捕获鼠标。真彩色与鼠标属于 P1（OQ-12）。

## 11. 终端的生命周期

- 启动：进入备用屏幕与原始模式，开启粘贴支持。
- 退出、错误、panic 三种情况都要恢复终端。安装 panic hook：先恢复终端，再输出 panic 信息。
- 尺寸小于 40 列或 10 行：居中显示一行提示，不渲染列表，不丢失状态。
- 尺寸变化：更新缓存的尺寸，重新计算可见范围，标记重绘。

**阻断错误界面独立于 `App`**。`AppService::open` 失败时（配置或清单损坏、数据库损坏、版本比程序新），`run` 不构造 `App`，直接渲染这一屏：说明、建议操作、可选的恢复入口。数据库损坏时，恢复入口调用 core 导出的 `recover_corrupt_database`，成功后重新走一遍打开流程。这一屏只响应恢复与退出两类按键。`App` 运行中途遇到损坏类的错误时，用同一个 `Overlay::Fatal` 显示同样的内容。

## 12. 可测试性

视图的渲染不直接调用服务：数据全部来自 `App` 里缓存的视图模型。测试用脚本化的事件驱动 `App`，再用 `TestBackend` 把结果渲染成文本比对。机制见 design/testing.md。`details_overlay` 快照覆盖 `top files: watch root` 与排序后的文件行；`details_overlay_uses_explorer_path_for_top_files` 覆盖从浏览器传当前 path 的行为（ADR-0020）。趋势由 `details_overlay_shows_sparkline_and_size_basis_change` 覆盖两种口径的块字符与带符号差值，`details_overlay_trend_placeholders_for_short_or_incomparable_history` 覆盖空/单份与摘要不一致占位，`details_overlay_keeps_the_snapshot_taken_when_it_opened` 覆盖扫描事件不刷新弹层（ADR-0021）。
