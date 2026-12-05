//! Overview totals, overlap handling, deltas, and direct usage.

use std::path::Path;

use crate::domain::{DirRecord, DirTotals, SnapshotMeta, Watch, WatchId};

use super::estimate::{Estimate, EstimateReason};

/// A watch directory and its current snapshot, used for overview totals.
pub struct WatchSummary<'a> {
    /// Watch entry.
    pub watch: &'a Watch,
    /// Current snapshot, if available.
    pub snapshot: Option<&'a SnapshotMeta>,
}

/// A set of overlap relationships: an outer watch directory contains several inner watch directories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlapGroup {
    /// Outer watch directory.
    pub outer: WatchId,
    /// Contained inner watch directories.
    pub inners: Vec<WatchId>,
}

/// Overview total result.
#[derive(Clone, Debug)]
pub struct OverviewAggregate {
    /// Sum of totals from all uncovered watch directories with snapshots; `None` if there are none.
    pub totals: Option<DirTotals>,
    /// Estimate marker for the total.
    pub estimated: Estimate,
    /// Overlap groups.
    pub overlap_groups: Vec<OverlapGroup>,
    /// Watch directories covered by an ancestor with a snapshot and excluded from the total.
    pub covered: Vec<WatchId>,
}

/// Check whether the path segments of `outer` are a prefix of those of `inner`, indicating containment.
fn contains_path(outer: &Path, inner: &Path) -> bool {
    let outer_parts: Vec<_> = outer.components().collect();
    let inner_parts: Vec<_> = inner.components().collect();
    outer_parts.len() < inner_parts.len()
        && outer_parts
            .iter()
            .zip(inner_parts.iter())
            .all(|(a, b)| a == b)
}

/// Compute the overview total. Only paths are compared; the file system is not accessed.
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

    // Covered: has its own snapshot and is contained by another ancestor that also has a snapshot.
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

    // If any overlap exists, the total is marked as an estimate: covered directories may use ancestor data from an earlier point in time.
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

/// Deltas between two snapshots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delta {
    /// Difference in allocated size.
    pub allocated: i128,
    /// Difference in logical size.
    pub logical: i128,
}

/// Reason why deltas are unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaUnavailable {
    /// No previous snapshot.
    NoPrevious,
    /// The configuration digests of the two snapshots differ, so the numbers are not comparable.
    ConfigChanged,
}

/// Compute deltas between two snapshots.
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

/// Size basis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeBasis {
    /// Allocated size.
    Allocated,
    /// Logical size.
    Logical,
}

/// Derive a directory's direct usage: its total minus the sum of its direct child directory totals. Negative values are treated as 0.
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
