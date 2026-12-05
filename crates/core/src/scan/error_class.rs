//! Scan-layer error decisions: which errors are fatal, which mean an entry vanished, and which require a retry.

use crate::domain::EntryErrorKind;
use crate::fs::EntryError;

/// A file entry that vanishes during a scan is not an error.
pub(crate) fn entry_vanished(error: &EntryError) -> bool {
    error.vanished
}

/// Resource exhaustion: retry with backoff at the directory level; record it as an error at the entry level.
pub(crate) fn exhausted(error: &EntryError) -> bool {
    error.kind == EntryErrorKind::ResourceExhausted
}
