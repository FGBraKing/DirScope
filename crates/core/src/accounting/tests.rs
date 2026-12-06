//! Unit tests and randomized-tree property tests for storage accounting.
// Panicking on fixture failures pinpoints the exact test case, so unwrap/expect is allowed here.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::PathBuf;

use crate::domain::{
    DirOwn, DirRecord, DirTotals, SnapshotMeta, Timestamp, Watch, WatchId, WatchOverrides,
};

use super::aggregate::aggregate;
use super::estimate::{Estimate, EstimateReason};
use super::overview::{
    DeltaUnavailable, SizeBasis, WatchSummary, aggregate_overview, delta, own_bytes,
};

fn node(parent: Option<u32>, own: DirOwn) -> DirRecord {
    DirRecord {
        dir_id: 0,
        parent_id: parent.map(|parent| parent as u64),
        name: String::new(),
        depth: 0,
        path: String::new(),
        own,
        totals: DirTotals::default(),
        flags: 0,
        scanned_at: Timestamp::UNIX_EPOCH,
        top_files: Vec::new(),
    }
}

#[test]
#[should_panic(expected = "invalid parent_id")]
fn aggregate_rejects_an_invalid_parent_id() {
    let mut nodes = vec![node(None, DirOwn::default())];
    nodes[0].parent_id = Some(99);
    aggregate(&mut nodes);
}

#[test]
fn accounting_totals_empty_dir() {
    let mut nodes = vec![node(None, DirOwn::default())];
    aggregate(&mut nodes);
    assert_eq!(
        nodes[0].totals,
        DirTotals {
            total_dirs: 1,
            ..DirTotals::default()
        }
    );
}

#[test]
fn accounting_totals_with_children() {
    let mut nodes = vec![
        node(
            None,
            DirOwn {
                logical_size: 10,
                allocated_size: 16,
                direct_files: 1,
                direct_dirs: 1,
                ..DirOwn::default()
            },
        ),
        node(
            Some(0),
            DirOwn {
                logical_size: 20,
                allocated_size: 24,
                direct_files: 2,
                ..DirOwn::default()
            },
        ),
    ];
    aggregate(&mut nodes);
    assert_eq!(nodes[0].totals.logical_size, 30);
    assert_eq!(nodes[0].totals.allocated_size, 40);
    assert_eq!(nodes[0].totals.total_files, 3);
    assert_eq!(nodes[0].totals.total_dirs, 2);
}

#[test]
fn aggregate_identity_on_hand_built_tree() {
    let mut nodes = vec![
        node(
            None,
            DirOwn {
                logical_size: 5,
                direct_files: 1,
                direct_dirs: 2,
                ..DirOwn::default()
            },
        ),
        node(
            Some(0),
            DirOwn {
                logical_size: 7,
                direct_files: 1,
                ..DirOwn::default()
            },
        ),
        node(
            Some(0),
            DirOwn {
                logical_size: 11,
                direct_files: 1,
                ..DirOwn::default()
            },
        ),
    ];
    aggregate(&mut nodes);
    for (index, current) in nodes.iter().enumerate() {
        let mut expected = crate::domain::DirTotals::from_own(current.own);
        expected.total_dirs = expected.total_dirs.saturating_add(1);
        for child in nodes
            .iter()
            .filter(|candidate| candidate.parent_id == Some(index as u64))
        {
            expected += child.totals;
        }
        assert_eq!(current.totals, expected, "I-1 at node {index}");
    }
}

/// Generate a random tree with a fixed-seed linear congruential generator.
struct Rand(u64);

impl Rand {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn build_random_tree(seed: u64) -> Vec<DirRecord> {
    let mut rand = Rand(seed);
    let mut nodes = vec![node(None, DirOwn::default())];
    let target_dirs = 2 + rand.below(20);
    while nodes.len() < target_dirs as usize {
        let parent = rand.below(nodes.len() as u64) as u32;
        let own = DirOwn {
            logical_size: rand.below(1000),
            allocated_size: rand.below(2000),
            direct_files: rand.below(10) as u32,
            direct_dirs: 0,
            symlinks: rand.below(3) as u32,
            others: rand.below(2) as u32,
            excluded: rand.below(2) as u32,
            errors_here: rand.below(2) as u32,
        };
        // direct_dirs is corrected later based on the actual number of child nodes.
        let mut child = node(Some(parent), own);
        nodes[parent as usize].own.direct_dirs += 1;
        // The aggregation algorithm does not rely on direct_dirs matching the child count, but the reference implementation does.
        child.own.direct_dirs = 0;
        nodes.push(child);
    }
    nodes
}

/// Naive recursive reference implementation: accumulate level by level through child nodes.
fn naive_totals(nodes: &[DirRecord]) -> Vec<DirTotals> {
    let mut result = vec![DirTotals::default(); nodes.len()];
    for index in (0..nodes.len()).rev() {
        let mut totals = DirTotals::from_own(nodes[index].own);
        totals.total_dirs = totals.total_dirs.saturating_add(1);
        let children: Vec<DirTotals> = nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.parent_id == Some(index as u64))
            .map(|(child_index, _)| result[child_index])
            .collect();
        for child in children {
            totals += child;
        }
        result[index] = totals;
    }
    result
}

#[test]
fn aggregate_matches_naive_on_64_random_trees() {
    for seed in 0..64_u64 {
        let mut nodes = build_random_tree(seed);
        let expected = naive_totals(&nodes);
        aggregate(&mut nodes);
        for (index, (actual, reference)) in nodes.iter().zip(expected.iter()).enumerate() {
            assert_eq!(actual.totals, *reference, "seed {seed}, node {index}");
        }
    }
}

fn watch(_id: &str, path: &str) -> Watch {
    Watch {
        id: WatchId::new(),
        path: PathBuf::from(path),
        canonical_path: PathBuf::from(path),
        overrides: WatchOverrides::default(),
        added_at: Timestamp::UNIX_EPOCH,
    }
}

fn snapshot(watch_id: &WatchId, logical: u64, digest: &str) -> SnapshotMeta {
    SnapshotMeta {
        scan_id: 1,
        watch_id: watch_id.clone(),
        status: crate::domain::ScanState::Complete,
        started_at: Timestamp::UNIX_EPOCH,
        finished_at: Timestamp::UNIX_EPOCH,
        totals: DirTotals {
            logical_size: logical,
            allocated_size: logical,
            total_files: 1,
            total_dirs: 1,
            subtree_errors: 0,
        },
        vanished: 0,
        hardlink_skipped: 0,
        hardlink_skipped_bytes: 0,
        errors_total: 0,
        config_digest: digest.to_owned(),
        partial_refresh_count: 0,
        last_partial_at: None,
    }
}

#[test]
fn overview_overlap_ancestor_covered() {
    let outer = watch("outer", "/w");
    let inner = watch("inner", "/w/a");
    let outer_snap = snapshot(&outer.id, 100, "d");
    let inner_snap = snapshot(&inner.id, 50, "d");
    let summaries = vec![
        WatchSummary {
            watch: &outer,
            snapshot: Some(&outer_snap),
        },
        WatchSummary {
            watch: &inner,
            snapshot: Some(&inner_snap),
        },
    ];
    let result = aggregate_overview(&summaries);
    assert_eq!(result.totals.expect("totals").logical_size, 100);
    assert!(result.covered.contains(&inner.id));
    assert!(result.estimated.estimated);
    assert_eq!(result.estimated.reason, Some(EstimateReason::Overlap));
}

#[test]
fn overview_ancestor_without_snapshot_does_not_cover() {
    let outer = watch("outer", "/w");
    let inner = watch("inner", "/w/a");
    let inner_snap = snapshot(&inner.id, 50, "d");
    let summaries = vec![
        WatchSummary {
            watch: &outer,
            snapshot: None,
        },
        WatchSummary {
            watch: &inner,
            snapshot: Some(&inner_snap),
        },
    ];
    let result = aggregate_overview(&summaries);
    assert_eq!(result.totals.expect("totals").logical_size, 50);
    assert!(result.covered.is_empty());
}

#[test]
fn overview_three_level_nesting() {
    let a = watch("a", "/w");
    let b = watch("b", "/w/a");
    let c = watch("c", "/w/a/b");
    let sa = snapshot(&a.id, 100, "d");
    let sb = snapshot(&b.id, 60, "d");
    let sc = snapshot(&c.id, 30, "d");
    let summaries = vec![
        WatchSummary {
            watch: &a,
            snapshot: Some(&sa),
        },
        WatchSummary {
            watch: &b,
            snapshot: Some(&sb),
        },
        WatchSummary {
            watch: &c,
            snapshot: Some(&sc),
        },
    ];
    let result = aggregate_overview(&summaries);
    assert_eq!(result.totals.expect("totals").logical_size, 100);
    assert_eq!(result.covered.len(), 2);
}

#[test]
fn overview_unrelated_paths_sum_directly() {
    let a = watch("a", "/a");
    let b = watch("b", "/b");
    let sa = snapshot(&a.id, 100, "d");
    let sb = snapshot(&b.id, 50, "d");
    let summaries = vec![
        WatchSummary {
            watch: &a,
            snapshot: Some(&sa),
        },
        WatchSummary {
            watch: &b,
            snapshot: Some(&sb),
        },
    ];
    let result = aggregate_overview(&summaries);
    assert_eq!(result.totals.expect("totals").logical_size, 150);
    assert!(!result.estimated.estimated);
    assert!(result.overlap_groups.is_empty());
}

#[test]
fn overview_cross_watch_hardlinks_mark_estimate() {
    let a = watch("a", "/a");
    let mut sa = snapshot(&a.id, 100, "d");
    sa.hardlink_skipped = 1;
    let summaries = vec![WatchSummary {
        watch: &a,
        snapshot: Some(&sa),
    }];
    let result = aggregate_overview(&summaries);
    assert_eq!(
        result.estimated.reason,
        Some(EstimateReason::CrossWatchHardLinks)
    );
}

#[test]
fn overview_empty_has_no_totals() {
    let summaries: Vec<WatchSummary<'_>> = Vec::new();
    let result = aggregate_overview(&summaries);
    assert!(result.totals.is_none());
}

#[test]
fn delta_without_previous() {
    let w = watch("a", "/a");
    let current = snapshot(&w.id, 100, "d");
    assert_eq!(delta(&current, None), Err(DeltaUnavailable::NoPrevious));
}

#[test]
fn delta_unavailable_when_config_changed() {
    let w = watch("a", "/a");
    let current = snapshot(&w.id, 100, "new");
    let previous = snapshot(&w.id, 50, "old");
    assert_eq!(
        delta(&current, Some(&previous)),
        Err(DeltaUnavailable::ConfigChanged)
    );
}

#[test]
fn overview_delta() {
    let w = watch("a", "/a");
    let current = snapshot(&w.id, 100, "same");
    let previous = snapshot(&w.id, 150, "same");
    let result = delta(&current, Some(&previous)).expect("delta");
    assert_eq!(result.logical, -50);
    assert_eq!(result.allocated, -50);
}

#[test]
fn own_bytes_subtracts_children() {
    let parent = DirRecord {
        dir_id: 0,
        parent_id: None,
        name: String::new(),
        depth: 0,
        path: String::new(),
        own: DirOwn::default(),
        totals: DirTotals {
            logical_size: 100,
            allocated_size: 120,
            ..DirTotals::default()
        },
        flags: 0,
        scanned_at: Timestamp::UNIX_EPOCH,
        top_files: Vec::new(),
    };
    let child = DirRecord {
        dir_id: 1,
        parent_id: Some(0),
        name: "a".to_owned(),
        depth: 1,
        path: "a".to_owned(),
        own: DirOwn::default(),
        totals: DirTotals {
            logical_size: 30,
            allocated_size: 40,
            ..DirTotals::default()
        },
        flags: 0,
        scanned_at: Timestamp::UNIX_EPOCH,
        top_files: Vec::new(),
    };
    assert_eq!(
        own_bytes(&parent, std::slice::from_ref(&child), SizeBasis::Logical),
        70
    );
    assert_eq!(own_bytes(&parent, &[child], SizeBasis::Allocated), 80);
}

#[test]
fn own_bytes_clamps_negative() {
    let parent = DirRecord {
        dir_id: 0,
        parent_id: None,
        name: String::new(),
        depth: 0,
        path: String::new(),
        own: DirOwn::default(),
        totals: DirTotals {
            logical_size: 10,
            ..DirTotals::default()
        },
        flags: 0,
        scanned_at: Timestamp::UNIX_EPOCH,
        top_files: Vec::new(),
    };
    let child = DirRecord {
        dir_id: 1,
        parent_id: Some(0),
        name: "a".to_owned(),
        depth: 1,
        path: "a".to_owned(),
        own: DirOwn::default(),
        totals: DirTotals {
            logical_size: 30,
            ..DirTotals::default()
        },
        flags: 0,
        scanned_at: Timestamp::UNIX_EPOCH,
        top_files: Vec::new(),
    };
    assert_eq!(own_bytes(&parent, &[child], SizeBasis::Logical), 0);
}

#[test]
fn estimate_reasons_are_distinct() {
    assert_ne!(EstimateReason::Overlap, EstimateReason::PartialRefresh);
    let estimate = Estimate::of(EstimateReason::AllocatedUnavailable);
    assert!(estimate.estimated);
    assert_eq!(estimate.reason, Some(EstimateReason::AllocatedUnavailable));
}

#[test]
fn hardlink_set_dedupes_by_inode() {
    use crate::fs::InodeKey;
    let set = super::hardlink::HardLinkSet::new();
    let key = InodeKey { dev: 1, ino: 2 };
    assert!(set.insert(key));
    assert!(!set.insert(key));
    assert_eq!(set.len(), 1);
}
