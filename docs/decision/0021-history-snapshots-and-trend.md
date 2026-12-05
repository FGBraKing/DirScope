# ADR-0021：历史快照与趋势

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-06） |
| 决策 | `history.retain` 生效并默认保留 5 份；TUI 详情弹层按保留快照画文本趋势与首尾差值，主列表与 CLI 不变 |

## 背景

ADR-0003 把"保留上一份快照用于增减量"定为 MVP 口径，完整历史与趋势放到 P1；OQ-15 悬着保留份数是否可配置。7-5 的业主确认把这两点收敛成有界实现：不做任意时间回看，也不改主列表的 delta 口径，只保留少量快照给详情弹层回答"体积怎么变"。7-4 已经把 schema 升到 v2 并建立了提交期清理的经验，本决策复用同一事务边界，不另起 v3。

## 决策

1. `[history] retain` 从预留键变为生效键：默认 `5`（当前快照加四份历史），允许 `2..=20`；越界报 `history.retain` 配置错误。`enabled` 仍只接受 `true`，其他值告警并忽略，不提供关闭历史的开关。配置校验不把 `retain` 纳入 config digest：它只影响保留份数，不改变计量口径。

2. 持久化层在 `commit_full_scan(watch_id, outcome, retain)` 中按 `retain` 清理：提交前按 `scan_id` 倒序列出该目录快照，算出超出数量后**先解除 `watch_state` 引用并删最旧快照，再插入新快照**，保持释放的页在同一事务内被复用。`watch_state.current/previous` 仍只服务主列表 delta：提交后 `previous` 取提交前的 `current`，与保留份数无关。新增 `snapshot_history(watch_id, limit)`，按 `scan_id` 倒序读最多 `limit` 份元数据；`scans(watch_id, scan_id DESC)` 索引追加到现有 v2 的建表 SQL 与 v1→v2 迁移，不升版本号。子树刷新不产生新快照，也不做保留清理。

3. 应用服务的 `WatchDetails` 携带 `history`（新→旧），由 `watch_details()` 在调用时一次性读取，数量上限取配置的 `retain`。TUI 详情弹层把它渲成一行文本：`trend: <sparkline>  change: <差值>`。块字符取 `▁▂▃▄▅▆▇█`，按历史大小线性归一化并按时间正序（旧→新）排列；差值取 oldest→newest 的 `Delta`，按 `display.size_basis` 选 allocated 或 logical，复用 `format_size` 并带正负号。历史不足两份时趋势显示 `-`、差值显示 `new`；首尾 `config_digest` 不一致时差值显示 `-`，不显示数字。主列表、总览、CLI 输出与 config digest 口径都不改。

4. 详情弹层打开时取一次数据；扫描事件只刷新总览与浏览器缓存，不重取弹层数据，所以扫描中的趋势行保持打开瞬间的快照。这是"点时间视图"，不是实时图。

## 备选方案

- **保留全部历史并提供时间回看**：能回答更细的问题，但存储与界面复杂度都无界，偏离"简单"原则；本决策只做有界 2..=20。
- **先插新再删旧**：实现更直观，但释放的页来不及被新快照复用，库文件涨到 `retain+1` 份的页数（RV-30 已量到这个现象）。
- **让 `watch_state.previous` 指向历史里的更旧一份**：能让详情多一个对比点，但会改变主列表 delta 的语义，违背"不改主列表"。
- **把趋势画进主列表**：信息密度更高，但会改变 7-4 之前的列表布局与快照测试；本批只在详情弹层追加一行。
- **扫描中持续重取详情数据**：趋势会跳动，且与"主列表沿用旧快照"的语义冲突；本批明确只取一次。

## 后果

- 每个监控目录最多 20 份快照；按 NFR-D-01 的单份预算，默认 5 份约 100 MB / 10 万目录，需要在部署时自行权衡磁盘预算。
- 详情弹层多一行文本；`details_overlay` 黄金快照随之更新。窄终端下该行与既有内容一样走截断逻辑。
- 趋势只表达"归一化后的相对形状"，不是等比例坐标轴；首尾差值才是精确数字。配置变化导致不可比时只显示 `-`。
- 老库在既有 v2 迁移路径上补齐索引，不需要用户再做额外升级步骤；`history.retain = 2` 的旧配置仍合法，行为与本批之前一致。
- 若将来需要按时间回看、任意跨度对比或实时趋势图，应重新评估本决策，而不是继续往详情弹层堆行。

## 关联

- 需求：[requirement.md](../requirement.md) 的 FR-D-05、FR-O-09、FR-T-10 与第 3.2 节；[oq.md](../oq.md) 的 OQ-15。
- 规格：[spec.md](../spec.md) 的配置、持久化与界面章节。
- 设计：[design/persistence.md](../design/persistence.md)、[design/service.md](../design/service.md)、[design/tui.md](../design/tui.md)、[design/config.md](../design/config.md)。
- 先前决策：[ADR-0003](./0003-history-snapshot-scope.md)（其"完整历史/P1"部分由本记录取代并细化）、[ADR-0020](./0020-top-n-files.md)（schema v2）。
- 验收：[reviews/2026-12-05-acceptance.md](../reviews/2026-12-05-acceptance.md) 第 9 章；原始输出 [data/2026-12-06-history-trend-gates.txt](../reviews/data/2026-12-06-history-trend-gates.txt)。
