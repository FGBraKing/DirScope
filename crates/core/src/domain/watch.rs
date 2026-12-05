//! Watch list entries and per-directory override configuration.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::Timestamp;

/// Stable identifier of a watch list entry, in 32-digit hexadecimal form for UUID v4.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WatchId(String);

impl WatchId {
    /// Generates a new identifier.
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().simple().to_string())
    }

    /// Returns the 32-digit hexadecimal string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Constructs from a 32-digit hexadecimal string, used to validate an id in the watch list.
    pub fn from_hex(text: &str) -> Result<Self, String> {
        if text.len() == 32 && text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            Ok(Self(text.to_owned()))
        } else {
            Err(format!("watch id must be 32 hex digits, got {text:?}"))
        }
    }
}

impl Default for WatchId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for WatchId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for WatchId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for WatchId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        if text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(Self(text))
        } else {
            Err(serde::de::Error::custom("watch id must be 32 hex digits"))
        }
    }
}

/// An entry in the watch list.
#[derive(Clone, Debug)]
pub struct Watch {
    /// Stable identifier.
    pub id: WatchId,
    /// Absolute path provided by the user, used for display and never changed afterwards.
    pub path: PathBuf,
    /// Canonicalized path, used to detect duplicates and overlaps.
    pub canonical_path: PathBuf,
    /// Per-directory override configuration.
    pub overrides: WatchOverrides,
    /// Time when it was added.
    pub added_at: Timestamp,
}

/// Per-watched-directory overrides of the global configuration. `None` means inherit the global configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchOverrides {
    /// Additional exclusion rules.
    pub exclude: Vec<String>,
    /// Whether to stay within one filesystem.
    pub same_filesystem: Option<bool>,
    /// Whether to include hidden entries.
    pub include_hidden: Option<bool>,
    /// Whether to deduplicate hard links.
    pub dedupe_hardlinks: Option<bool>,
}

impl WatchOverrides {
    /// Returns true when all overrides are defaults; skipped during serialization.
    pub fn is_default(&self) -> bool {
        self.exclude.is_empty()
            && self.same_filesystem.is_none()
            && self.include_hidden.is_none()
            && self.dedupe_hardlinks.is_none()
    }
}
