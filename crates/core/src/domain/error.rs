//! Entry error classification, error lists, and fatal scan errors.

use std::collections::BTreeMap;

/// Categories of entry-level errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryErrorKind {
    /// Permission denied.
    PermissionDenied,
    /// General I/O error.
    Io,
    /// Resource exhaustion, such as too few file handles.
    ResourceExhausted,
    /// Other errors.
    Other,
}

/// A single entry-level error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorEntry {
    /// Path of the entry that caused the error.
    pub path: String,
    /// Error category.
    pub kind: EntryErrorKind,
    /// Error description.
    pub message: String,
}

/// Maximum number of stored error details per scan.
pub const MAX_STORED_ERRORS: usize = 1000;

/// Summary of errors for one scan. Stores at most [`MAX_STORED_ERRORS`] details; beyond that, only counts are accumulated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErrorList {
    /// Error details.
    pub entries: Vec<ErrorEntry>,
    /// Total number of errors, including those without stored details.
    pub total: u32,
    /// Error counts by category.
    pub by_kind: BTreeMap<EntryErrorKind, u32>,
}

/// Builds an [`ErrorList`]: stores at most `MAX_STORED_ERRORS` details; beyond that, only counts are accumulated.
#[derive(Debug, Default)]
pub struct ErrorListBuilder {
    entries: Vec<ErrorEntry>,
    total: u32,
    by_kind: BTreeMap<EntryErrorKind, u32>,
}

impl ErrorListBuilder {
    /// Records an error.
    pub fn push(&mut self, kind: EntryErrorKind, message: &str) {
        self.total = self.total.saturating_add(1);
        let count = self.by_kind.entry(kind).or_insert(0);
        *count = count.saturating_add(1);
        if self.entries.len() < MAX_STORED_ERRORS {
            self.entries.push(ErrorEntry {
                path: String::new(),
                kind,
                message: message.to_owned(),
            });
        }
    }

    /// Records an error with a path.
    pub fn push_at(&mut self, path: &str, kind: EntryErrorKind, message: &str) {
        self.total = self.total.saturating_add(1);
        let count = self.by_kind.entry(kind).or_insert(0);
        *count = count.saturating_add(1);
        if self.entries.len() < MAX_STORED_ERRORS {
            self.entries.push(ErrorEntry {
                path: path.to_owned(),
                kind,
                message: message.to_owned(),
            });
        }
    }

    /// Total number of errors.
    pub fn total(&self) -> u32 {
        self.total
    }

    /// Merges another builder's result. The detail limit still applies: details that do not fit are counted only in the total and per-category counts.
    pub fn merge(&mut self, other: Self) {
        self.total = self.total.saturating_add(other.total);
        for (kind, count) in other.by_kind {
            let target = self.by_kind.entry(kind).or_insert(0);
            *target = target.saturating_add(count);
        }
        for entry in other.entries {
            if self.entries.len() < MAX_STORED_ERRORS {
                self.entries.push(entry);
            }
        }
    }

    /// Builds an `ErrorList`.
    pub fn into_list(self) -> ErrorList {
        ErrorList {
            entries: self.entries,
            total: self.total,
            by_kind: self.by_kind,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::{ErrorListBuilder, MAX_STORED_ERRORS};

    #[test]
    fn error_kind_counts_saturate_instead_of_wrapping() {
        let mut builder = ErrorListBuilder::default();
        // Bypass the detail cap: only counters matter for this invariant.
        builder.by_kind.insert(super::EntryErrorKind::Io, u32::MAX);
        builder.total = u32::MAX;
        for _ in 0..3 {
            builder.push(super::EntryErrorKind::Io, "still failed");
        }
        let list = builder.into_list();
        assert_eq!(list.total, u32::MAX);
        assert_eq!(list.by_kind[&super::EntryErrorKind::Io], u32::MAX);
        assert_eq!(list.entries.len(), 3.min(MAX_STORED_ERRORS));
    }
}

/// Fatal error that aborts a scan. Such errors are not committed; the old snapshot remains unchanged.
#[derive(Debug, thiserror::Error)]
pub enum ScanFatalError {
    /// The root directory does not exist, is not a directory, or is not readable.
    #[error("root directory is not accessible: {0}")]
    RootInaccessible(String),
    /// The scan was cancelled.
    #[error("scan cancelled")]
    Cancelled,
    /// Internal scan error.
    #[error("internal error: {0}")]
    Internal(String),
}
