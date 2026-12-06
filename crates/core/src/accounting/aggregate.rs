//! Bottom-up aggregation: add each directory's totals to its parent record.

use crate::domain::{DirRecord, DirTotals};

/// Fill each record's totals in place. The array is in creation order, with parents always before their children.
pub(crate) fn aggregate(nodes: &mut [DirRecord]) {
    for node in nodes.iter_mut() {
        let mut totals = DirTotals::from_own(node.own);
        // Each node also counts as a directory itself.
        totals.total_dirs = totals.total_dirs.saturating_add(1);
        node.totals = totals;
    }
    for index in (0..nodes.len()).rev() {
        let Some(parent_id) = nodes[index].parent_id else {
            continue;
        };
        let parent = parent_id as usize;
        debug_assert!(
            parent < nodes.len() && parent != index,
            "invalid parent_id {parent_id} on node {index}"
        );
        if parent >= nodes.len() || parent == index {
            continue;
        }
        let totals = nodes[index].totals;
        nodes[parent].totals += totals;
    }
}
