# 详细设计：存储计量

| 项 | 内容 |
|---|---|
| 对应需求 | FR-S-02 至 FR-S-05、FR-S-17、FR-O-02、FR-O-08、FR-O-09、FR-E-04 |
| 关联规格 | spec.md 第 2 章（计量语义，这里是它的算法实现） |
| 关联决策 | [ADR-0004](../decision/0004-requirement-rulings.md) 中的 A-01、A-05 至 A-07、G-10；[ADR-0008](../decision/0008-scan-engine-structure.md) |
| 位置 | `crates/core/src/accounting/` |

## 1. 职责

accounting 是纯逻辑：输入是条目与节点，输出是统计与标记。没有 I/O，没有全局状态，所有函数都可以在内存里测试。

| 文件 | 内容 |
|---|---|
| `mod.rs` | 对外接口 |
| `classify.rs` | 条目分类 |
| `aggregate.rs` | 自底向上聚合 |
| `hardlink.rs` | 硬链接去重集合 |
| `estimate.rs` | 估算标记 |
| `overview.rs` | 总览合计、重叠处理、增减量 |

排除规则与挂载点判断依赖扫描配置和路径，属于扫描引擎（design/scanning.md），不在这里。

## 2. 条目分类（classify.rs）

```rust
pub enum Action { CountFile, CountDir, CountSymlink, CountOther }

pub fn classify(entry: &EntryStat) -> Action;
```

| 条目类型 | 判定 | 计入大小 | 计数 |
|---|---|---|---|
| 常规文件 | `EntryKind::File` | 是 | `direct_files` |
| 子目录 | `EntryKind::Dir` | 目录自身 inode 的块（D-08：计入；APFS 上恒为 0 块，已实测） | `direct_dirs` |
| 符号链接 | `EntryKind::Symlink` | 否 | `symlinks` |
| 其他 | `EntryKind::Other` | 否 | `others` |

分类只看条目类型。隐藏条目与排除规则在分类之前处理。

## 3. 聚合（aggregate.rs）

```rust
/// 输入节点数组，原地填充每个节点的 `totals`。
pub fn aggregate(nodes: &mut [DirNode]);
```

节点数组按创建顺序排列，任意节点的父节点排在它前面（不变量 I-2）。算法分两步：

```
第一步：每个节点的合计初始化为它自己的直属值
    for node in nodes:
        node.totals = DirTotals::from_own(node.own)

第二步：从最后一个节点向前遍历，把合计累加到父节点
    for i in (0..nodes.len()).rev():
        if let Some(p) = nodes[i].parent:
            nodes[p].totals += nodes[i].totals      // 五个字段分别相加
```

- 复杂度与节点数成线性关系，没有堆分配，没有锁。
- `DirTotals::from_own`：`logical_size`、`allocated_size`、`total_files`（取 `direct_files`）、`total_dirs`（取 0）、`subtree_errors`（取 `errors_here`）。聚合时每个节点自身另加 1 个目录，子目录数由子节点累加。`total_dirs` 不取 `direct_dirs`：那样再累加子节点会把每个子目录计两次（4-3 实现时修正）。
- 聚合完成后，不变量 I-1 对每个节点成立。

## 4. 硬链接去重（hardlink.rs）

```rust
pub struct HardLinkSet(Mutex<HashSet<InodeKey>>);

/// 第一次见到这个 inode 时返回 true，之后返回 false。
pub fn insert(&self, key: InodeKey) -> bool;
```

- 只在开启去重且 `nlink > 1` 时调用。返回 `false` 时，调用方跳过大小累加，并累加 `hardlink_skipped` 与 `hardlink_skipped_bytes`。
- `direct_files` 的计数不受影响，它数的是目录项。
- 一个 `HardLinkSet` 实例对应一次扫描。去重范围就是这一棵树或这一棵子树。
- 互斥锁只在多链接文件之间竞争，没有多链接文件时没有开销。

## 5. 估算标记（estimate.rs）

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstimateReason {
    /// 合计里有互相重叠的监控目录。
    Overlap,
    /// 平台不提供分配块数。
    AllocatedUnavailable,
    /// 合计里含局部刷新的数据。
    PartialRefresh,
    /// 参与合计的树里存在硬链接，跨越监控目录边界的链接可能被重复计入。
    CrossWatchHardLinks,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Estimate { pub estimated: bool, pub reason: Option<EstimateReason> }
```

视图模型里的每个数字都带一个 `Estimate`。展示层照此显示 `≈`，不自行判断。

## 6. 总览合计（overview.rs）

```rust
pub struct WatchSummary<'a> {
    pub watch: &'a Watch,
    pub snapshot: Option<&'a SnapshotMeta>,
}

pub struct OverlapGroup { pub outer: WatchId, pub inners: Vec<WatchId> }

pub struct OverviewAggregate {
    pub totals: Option<DirTotals>,
    pub estimated: Estimate,
    pub overlap_groups: Vec<OverlapGroup>,
    /// 被祖先覆盖、没有计入合计的监控目录。
    pub covered: Vec<WatchId>,
}

pub fn aggregate_overview(watches: &[WatchSummary]) -> OverviewAggregate;
```

算法：

1. 对每一对监控目录，比较 `canonical_path` 的路径段：A 的路径段序列是 B 的前缀，就认为 A 包含 B。只比较路径，不访问文件系统。
2. 有快照、并且被一个同样有快照的祖先监控目录包含的目录，是"被覆盖的"，不计入合计。祖先没有快照时，后代照常计入。
3. 合计是所有未被覆盖、且有快照的监控目录的 `totals` 之和。一个都没有时合计为 `None`。
4. 存在重叠时，合计带 `EstimateReason::Overlap`。参与合计的快照里只要有任何一份报告过硬链接去重（`hardlink_skipped > 0`），合计就带 `EstimateReason::CrossWatchHardLinks`：这些树里存在硬链接，而跨越监控目录边界的链接会被重复计入。

合计是估算值的原因：被覆盖的目录自己可能有更新的快照，但合计里用的是祖先快照中那一部分的数值，两者的扫描时间可能不同。

`OverlapGroup` 供界面标出 `subset` 并生成提示行。

## 7. 增减量

```rust
pub struct Delta { pub allocated: i128, pub logical: i128 }

pub enum DeltaUnavailable { NoPrevious, ConfigChanged }

pub fn delta(current: &SnapshotMeta, previous: Option<&SnapshotMeta>)
    -> Result<Delta, DeltaUnavailable>;
```

- 没有上一份快照：`NoPrevious`，界面显示 `new`。
- 两份快照的 `config_digest` 不同：`ConfigChanged`，界面显示 `-`。排除规则或计量配置变了，两次的数字没有可比性。
- 其余情况返回两个口径的差值。

## 8. 直属占用

```rust
pub enum SizeBasis { Allocated, Logical }

pub fn own_bytes(dir: &DirRecord, children: &[DirRecord], basis: SizeBasis) -> u64;
```

等于当前目录的合计减去直接子目录合计之和，是推导量。结果为负说明数据不一致，按 0 处理并记一条日志。

## 9. 正确性验证

- **单元测试**：手工构造的小树，覆盖空目录、只有散文件的目录、带无法访问子目录的树。
- **属性测试**：用固定种子的随机树生成器（design/testing.md），对每棵树断言不变量 I-1，并与朴素递归的参考实现逐字段比较。
- **重叠用例**：祖先有快照、祖先没有快照、三层嵌套、互不相关的路径四种情况。
