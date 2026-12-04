//! 自底向上聚合：把每个目录的合计累加到父节点。

use crate::domain::DirTotals;
use crate::scan::node::DirNode;

/// 原地填充每个节点的合计。节点数组按创建顺序排列，父节点总在子节点之前。
pub fn aggregate(nodes: &mut [DirNode]) {
    for node in nodes.iter_mut() {
        let mut totals = DirTotals::from_own(node.own);
        // 每个节点自身也算一个目录。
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
