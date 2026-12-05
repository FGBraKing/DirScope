//! Directory nodes during a scan. Nodes are stored in creation order, so a parent always precedes its children.

use super::TopFileCandidate;
use crate::domain::{DirOwn, DirTotals};

/// Direct statistics and parent-child relationships of a directory during a scan.
#[derive(Clone, Debug, Default)]
pub struct DirNode {
    /// Index of the parent node in the node array; `None` for the root.
    pub parent: Option<u32>,
    /// Directory name.
    pub name: String,
    /// Path relative to the monitored directory root, separated by `/`; the root is the empty string.
    pub path: String,
    /// Depth relative to the monitored directory root; the root is 0.
    pub depth: u32,
    /// Direct statistics.
    pub own: DirOwn,
    /// Totals. 4-2 fills these with direct values; 4-3 replaces them with bottom-up aggregation.
    pub totals: DirTotals,
    /// Flag bits.
    pub flags: u8,
    /// Bounded Top-N candidates for this directory.
    pub top_files: Vec<TopFileCandidate>,
}
