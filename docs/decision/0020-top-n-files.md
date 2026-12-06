# ADR-0020：Top-N 大文件

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-06） |
| 决策 | 每目录只保留有界 Top-N，持久化到 schema v2 的 `top_files` 表，并经应用服务供 TUI 与 CLI 展示 |

## 背景

FR-E-12 要求在目录浏览器里查看每个目录最大的若干文件。此前的需求与规格强调流式扫描、不保留全量逐文件记录、只存目录级数据，直接保存所有文件的元数据会推翻这个边界：内存与数据库体积都随文件数增长，且 100 万文件的扫描预算是按"只留目录级聚合"制定的。

7-4 需要同时满足三个约束：保留足够回答"哪些文件最占空间"的信息；内存仍然只随目录数增长；并行扫描与串行扫描得到完全相同的 Top-N。硬链接让第三点更难：计量合计按 `(dev, ino)` 在单次扫描内去重，但某个硬链接的另一个别名是否进入某个目录的候选，不能依赖工作线程处理目录的先后。业主于 2026-12-06 确认了以下口径。

## 决策

1. 扫描期逐文件流式扫描不变；每个目录只保留有界 Top-N，默认 10，配置键为 `[top_files] count`，允许 `0..=100`（0 关闭 Top-N，仍保留目录级聚合）。候选按 allocated size 降序、同大小按 name 升序排列，同时记录 logical size。只有常规文件进入候选；目录与符号链接不进入，隐藏和排除规则仍按既有扫描语义先生效。

2. 候选上限是每目录 N，不保留全量文件。实现采用有界的候选数组：读入一个文件后按排序位置插入，再截断到 N；这把内存上界固定为每目录 N 条，不随该目录文件总数增长。N=0 时不构造候选；N 的上限为 100，此时带文件树约 11 KB/目录、百万目录约 11 GB，属于用户自选代价，默认仍为 10。输出顺序又正好是 allocated size 与 name 的字典序，用有界数组比维护小顶堆后再排序更简单。

3. Top-N 的硬链接去重与计量合计的硬链接去重是两套独立集合。计量仍用原有的 `(dev, ino)` 集合决定是否重复计入合计；Top-N 候选另带 inode，在遍历结束后按目录 path 字典序、目录内候选排序顺序，用独立的 inode 集合去重。这样并行与串行都能得到同一份结果。代价是某个目录若多个别名都进入候选，移除重复后可能少于 N，不回补未进入候选的文件。

4. SQLite schema 从 v1 升到 v2。新增 `top_files(scan_id, dir_id, seq, name, allocated_size, logical_size)`，主键 `(scan_id, dir_id, seq)`，并级联到 `dir_stats` 与 `scans`。新库和迁移都建表；子树刷新在一个事务里显式删除旧 `top_files` 再插入新候选。迁移索引按 v1→v2 对齐，修正 `MIGRATIONS[0]` 的 off-by-one。

5. `[top_files] count` 不进入 config digest，与 `scan.jobs` 同理：它只改变保留多少条候选，不改变计量合计口径，也不应让两份原本可比快照因展示条数不同而失去增减量。

6. 展示与查询统一走应用服务：新增 `AppService::top_files(&WatchId, &str, limit)`；`DirViewModel` 与 `WatchDetails` 携带当前目录 Top-N。TUI 从总览打开详情时传 watch 根，也就是空 path，并显示 `watch root`；从浏览器打开时传当前 path。CLI `report --top N` 在 JSON 和文本中为各报告目录输出 Top-N，字段名为 `top_files`，包含 `name`、`allocated_size`、`logical_size`；文本行格式为 `  name  allocated: X  logical: Y`。未传 `--top` 时 JSON 省略该字段，文本不输出。

## 备选方案

- **保存全量逐文件元数据**：查询最灵活，但内存与数据库体积随文件数增长，违背 NFR-M-02 与 NFR-D-01 的预算，也推翻"只存目录级数据"的原口径。
- **每目录维护小顶堆**：渐进意义上插入更快，但 N 上限只有 100，堆仍需驻留 N 条候选，输出还要按 allocated size 与 name 全量排序；有界数组更短、更容易测试，也直接给出最终顺序。
- **在遍历过程中共享 Top-N 去重集合**：实现直观，但并行下由哪个目录先登记 inode 取决于调度，结果不稳定；还会让保留下来的候选依赖遍历顺序。
- **去重后从全量文件回补到 N**：能保证满额，但必须保存全量文件，回到被否决的第一案；本批明确接受少于 N。
- **把 `top_files.count` 纳入 config digest**：能严格区分配置，但会让只改变展示条数的两次扫描不可比，与增减量口径冲突。

## 后果

- 放宽的是"不存逐文件数据"的字面表达，不是无界保留：仍不读文件内容，仍逐文件流式扫描，只在每目录保留最多 N 条候选，且 N 有硬上限。
- 内存从"只随目录数增长"变成"随目录数乘以有界 N 增长"；N=0 关闭该内存项，N 上限为 100（约 11 KB/目录、百万目录约 11 GB），默认 10 不改变原预算的量级。
- 某个目录的 Top-N 在去重后可能少于 N；这是已确认的代价，不回补未进入候选的文件。
- 数据库新增一张表并升级到 v2，旧库需要迁移；子树刷新必须同时替换 `dir_stats` 与 `top_files`，否则详情会读到上一版候选。
- 目录、符号链接与其他非常规文件不进入 Top-N；排除规则与隐藏文件规则继续按扫描口径生效。
- 如果将来需要任意文件级查询、回补到 N，或 N 上限显著上调并影响内存预算，应重新评估本决策。

## 关联

- 需求：[requirement.md](../requirement.md) 的 FR-E-12、FR-S-01、FR-D-06、FR-K-01。
- 规格：[spec.md](../spec.md) 第 2、3、4、5、6、7 章。
- 设计：[design/scanning.md](../design/scanning.md)、[design/persistence.md](../design/persistence.md)、[design/service.md](../design/service.md)、[design/config.md](../design/config.md)、[design/cli.md](../design/cli.md)、[design/tui.md](../design/tui.md)、[design/domain-model.md](../design/domain-model.md)。
- 路线图与验收：[roadmap.md](../roadmap.md) 第 2 章、[reviews/2026-12-05-acceptance.md](../reviews/2026-12-05-acceptance.md) 第 8 章。
