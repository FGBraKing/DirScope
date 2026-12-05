//! Entry classification: determined only by entry type; the scan engine handles hidden and exclusion rules before classification.

use crate::fs::{EntryKind, EntryStat};

/// The counting action for an entry.
// Variant names follow the contract in design/accounting.md and keep the Count prefix consistently.
#[allow(clippy::enum_variant_names)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Count toward `direct_files` and size.
    CountFile,
    /// Count toward `direct_dirs` and the blocks of the directory's own inode.
    CountDir,
    /// Count toward `symlinks`; do not count size.
    CountSymlink,
    /// Count toward `others`; do not count size.
    CountOther,
}

/// Classify by entry type.
pub fn classify(entry: &EntryStat) -> Action {
    match entry.kind {
        EntryKind::File => Action::CountFile,
        EntryKind::Dir => Action::CountDir,
        EntryKind::Symlink => Action::CountSymlink,
        EntryKind::Other => Action::CountOther,
    }
}
