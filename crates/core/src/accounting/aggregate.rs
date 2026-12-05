//! Bottom-up aggregation: add each directory's totals to its parent node.

use crate::domain::DirTotals;
use crate::scan::node::DirNode;

/// Fill each node's totals in place. The node array is in creation order, with parents always before their children.
pub fn aggregate(nodes: &mut [DirNode]) {
    for node in nodes.iter_mut() {
        let mut totals = DirTotals::from_own(node.own);
        // Each node also counts as a directory itself.
        totals.total_dirs = totals.total_dirs.saturating_add(1);
        node.totals = totals;
    }
    for index in (0..nodes.len()).rev() {
        let Some(parent) = nodes[index].parent else {
            continue;
        };
        let parent = parent as usize;
        if parent >= nodes.len() || parent == index {
            continue;
        }
        let totals = nodes[index].totals;
        nodes[parent].totals += totals;
    }
}
