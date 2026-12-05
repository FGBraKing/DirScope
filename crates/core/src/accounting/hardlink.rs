//! Set for hard-link deduplication within a single scan.

use std::collections::HashSet;
use std::sync::Mutex;

use crate::fs::InodeKey;

/// Track inodes of multi-link files that have been seen. Returns true on first sight.
#[derive(Debug, Default)]
pub struct HardLinkSet(Mutex<HashSet<InodeKey>>);

impl HardLinkSet {
    /// Create a new empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return true the first time `key` is seen, and false afterwards.
    pub fn insert(&self, key: InodeKey) -> bool {
        let mut inner = self.0.lock().unwrap_or_else(|error| error.into_inner());
        inner.insert(key)
    }

    /// Number of inodes recorded in the set; used only in tests to assert deduplication results.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        let inner = self.0.lock().unwrap_or_else(|error| error.into_inner());
        inner.len()
    }
}
