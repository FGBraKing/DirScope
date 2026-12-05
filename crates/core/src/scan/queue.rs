//! Queue of directories awaiting processing. 4-2 runs only the serial path, where the calling thread owns the queue.

use std::collections::VecDeque;

/// LIFO directory stack storing node indices in the node array.
///
/// Depth-first traversal makes metadata for adjacent directories more likely to remain in the kernel cache, reducing traversal time on deep trees.
#[derive(Debug, Default)]
pub(crate) struct DirQueue {
    pending: VecDeque<u32>,
}

impl DirQueue {
    /// Create an empty queue.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Enqueue one directory node.
    pub(crate) fn push(&mut self, node: u32) {
        self.pending.push_back(node);
    }

    /// Take the next directory node: the most recently enqueued subdirectory has priority.
    pub(crate) fn pop(&mut self) -> Option<u32> {
        self.pending.pop_back()
    }
}
