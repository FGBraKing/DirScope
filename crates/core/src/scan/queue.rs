//! Queue of directories awaiting processing. 4-2 runs only the serial path, where the calling thread owns the queue.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use crate::fs::InodeKey;

/// One directory waiting for its turn in the traversal.
///
/// Keeping the real path and ancestor stack here instead of in a node-indexed side table
/// lets both drop as soon as the directory is processed (ADR-0025).
#[derive(Debug)]
pub(crate) struct PendingDir {
    /// Position of this directory in the node array.
    pub(crate) index: u32,
    /// Real path used for `read_dir`; differs from `root.join(path)` only for followed symlinks.
    pub(crate) actual_path: PathBuf,
    /// Ancestor stack for symlink loop detection; empty when symlink following is off.
    pub(crate) ancestors: Arc<Vec<InodeKey>>,
}

/// LIFO directory stack storing pending directories.
///
/// Depth-first traversal makes metadata for adjacent directories more likely to remain in the kernel cache, reducing traversal time on deep trees.
#[derive(Debug, Default)]
pub(crate) struct DirQueue {
    pending: VecDeque<PendingDir>,
}

impl DirQueue {
    /// Create an empty queue.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Enqueue one directory.
    pub(crate) fn push(&mut self, dir: PendingDir) {
        self.pending.push_back(dir);
    }

    /// Take the next directory: the most recently enqueued subdirectory has priority.
    pub(crate) fn pop(&mut self) -> Option<PendingDir> {
        self.pending.pop_back()
    }
}
