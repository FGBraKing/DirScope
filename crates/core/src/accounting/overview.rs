//! 总览合计、重叠处理、增减量与直属占用。

use std::path::Path;

use crate::domain::{DirRecord, DirTotals, SnapshotMeta, Watch, WatchId};

use super::estimate::{Estimate, EstimateReason};

/// 一个监控目录及其当前快照，供总览合计使用。
pub struct WatchSummary<'a> {
    /// 监控条目。
    pub watch: &'a Watch,
    /// 当前快照，可能没有。
    pub snapshot: Option<&'a SnapshotMeta>,
}

/// 一组重叠关系：外层监控目录包含若干内层监控目录。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlapGroup {
    /// 外层监控目录。
    pub outer: WatchId,
    /// 被包含的内层监控目录。
    pub inners: Vec<WatchId>,
}

/// 总览合计结果。
#[derive(Clone, Debug)]
pub struct OverviewAggregate {
    /// 所有未被覆盖且有快照的监控目录的合计之和；没有时为 `None`。
    pub totals: Option<DirTotals>,
    /// 合计的估算标记。
    pub estimated: Estimate,
    /// 重叠关系组。
    pub overlap_groups: Vec<OverlapGroup>,
    /// 被有快照的祖先覆盖、没有计入合计的监控目录。
    pub covered: Vec<WatchId>,
}

/// 判断 `outer` 的路径段是否是 `inner` 的路径段前缀，即包含关系。
fn contains_path(outer: &Path, inner: &Path) -> bool {
    let outer_parts: Vec<_> = outer.components().collect();
    let inner_parts: Vec<_> = inner.components().collect();
    outer_parts.len() < inner_parts.len()
        && outer_parts
            .iter()
            .zip(inner_parts.iter())
            .all(|(a, b)| a == b)
}

/// 计算总览合计。只比较路径，不访问文件系统。
pub fn aggregate_overview(watches: &[WatchSummary<'_>]) -> OverviewAggregate {
    let mut groups: Vec<OverlapGroup> = Vec::new();
    for (i, summary) in watches.iter().enumerate() {
        let mut inners = Vec::new();
        for (j, other) in watches.iter().enumerate() {
            if i != j && contains_path(&summary.watch.canonical_path, &other.watch.canonical_path) {
                inners.push(other.watch.id.clone());
            }
        }
        if !inners.is_empty() {
            groups.push(OverlapGroup {
                outer: summary.watch.id.clone(),
                inners,
            });
        }
    }

    // 被覆盖：自己有快照，且被另一个同样有快照的祖先包含。
    let mut covered = Vec::new();
    let mut totals: Option<DirTotals> = None;
    let mut has_cross_watch_hardlinks = false;

    for summary in watches {
        let Some(snapshot) = summary.snapshot else {
            continue;
        };
        let is_covered = watches.iter().any(|other| {
            other.snapshot.is_some()
                && contains_path(&other.watch.canonical_path, &summary.watch.canonical_path)
        });
        if is_covered {
            covered.push(summary.watch.id.clone());
            continue;
        }
        match &mut totals {
            Some(total) => *total += snapshot.totals,
            None => totals = Some(snapshot.totals),
        }
        if snapshot.hardlink_skipped > 0 {
            has_cross_watch_hardlinks = true;
        }
    }

    // 存在任意重叠关系时，合计都带估算标记：被覆盖的目录用的可能是祖先在更早时间点的数据。
    let estimated = if !groups.is_empty() {
        Estimate::of(EstimateReason::Overlap)
    } else if has_cross_watch_hardlinks {
        Estimate::of(EstimateReason::CrossWatchHardLinks)
    } else {
        Estimate::default()
    };

    OverviewAggregate {
        totals,
        estimated,
        overlap_groups: groups,
        covered,
    }
}

/// 两份快照的增减量。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delta {
    /// 分配大小的差值。
    pub allocated: i128,
    /// 逻辑大小的差值。
    pub logical: i128,
}

/// 增减量不可用的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaUnavailable {
    /// 没有上一份快照。
    NoPrevious,
    /// 两份快照的配置摘要不同，数字不可比。
    ConfigChanged,
}

/// 计算两份快照的增减量。
pub fn delta(
    current: &SnapshotMeta,
    previous: Option<&SnapshotMeta>,
) -> Result<Delta, DeltaUnavailable> {
    let previous = previous.ok_or(DeltaUnavailable::NoPrevious)?;
    if current.config_digest != previous.config_digest {
        return Err(DeltaUnavailable::ConfigChanged);
    }
    Ok(Delta {
        allocated: i128::from(current.totals.allocated_size)
            - i128::from(previous.totals.allocated_size),
        logical: i128::from(current.totals.logical_size) - i128::from(previous.totals.logical_size),
    })
}

/// 大小口径。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeBasis {
    /// 分配大小。
    Allocated,
    /// 逻辑大小。
    Logical,
}

/// 推导一个目录的直属占用：合计减去直接子目录合计之和。负数按 0 处理。
pub fn own_bytes(dir: &DirRecord, children: &[DirRecord], basis: SizeBasis) -> u64 {
    let (total, child_total) = match basis {
        SizeBasis::Allocated => (
            dir.totals.allocated_size,
            children.iter().fold(0_u64, |sum, child| {
                sum.saturating_add(child.totals.allocated_size)
            }),
        ),
        SizeBasis::Logical => (
            dir.totals.logical_size,
            children.iter().fold(0_u64, |sum, child| {
                sum.saturating_add(child.totals.logical_size)
            }),
        ),
    };
    total.saturating_sub(child_total)
}
