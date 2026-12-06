//! Reading, writing, validation, and atomic writes for `watchlist.toml`.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::domain::{Timestamp, Watch, WatchId, WatchOverrides};

use super::ConfigError;

const FILE_HEADER: &str = concat!(
    "# This file is maintained by DirScope.\n",
    "# Manual edits will be overwritten on the next update.\n",
    "# Overrides equal to the defaults are omitted.\n\n",
);

#[derive(Serialize, Deserialize, Default)]
struct WatchlistFile {
    #[serde(default, rename = "watch")]
    watches: Vec<WatchFile>,
}

#[derive(Serialize, Deserialize)]
struct WatchFile {
    id: String,
    path: String,
    added_at: String,
    #[serde(default, skip_serializing_if = "WatchOverrides::is_default")]
    overrides: WatchOverrides,
}

/// Write the in-memory watchlist as TOML. Do not write overrides that match default values.
pub fn serialize_watchlist(watches: &[Watch]) -> Result<String, ConfigError> {
    let file = WatchlistFile {
        watches: watches
            .iter()
            .map(|watch| WatchFile {
                id: watch.id.as_str().to_owned(),
                path: watch.path.to_string_lossy().into_owned(),
                added_at: watch.added_at.to_rfc3339(),
                overrides: watch.overrides.clone(),
            })
            .collect(),
    };
    let body = toml::to_string_pretty(&file).map_err(|error| ConfigError::InvalidValue {
        key: "watchlist".to_owned(),
        message: error.to_string(),
    })?;
    Ok(format!("{FILE_HEADER}{body}"))
}

/// Parse a watchlist from TOML text. If any entry is invalid, treat the whole watchlist as corrupted.
pub fn parse_watchlist(text: &str) -> Result<Vec<Watch>, ConfigError> {
    let file: WatchlistFile = toml::from_str(text)?;
    let mut watches = Vec::with_capacity(file.watches.len());
    let mut seen = Vec::new();
    for (index, entry) in file.watches.iter().enumerate() {
        let number = index + 1;
        if entry.id.len() != 32 || !entry.id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ConfigError::WatchlistInvalid {
                index: number,
                message: format!("id must be 32 hex digits, got {:?}", entry.id),
            });
        }
        if seen.contains(&entry.id) {
            return Err(ConfigError::WatchlistInvalid {
                index: number,
                message: format!("duplicate id {:?}", entry.id),
            });
        }
        seen.push(entry.id.clone());

        let path = PathBuf::from(&entry.path);
        if !path.is_absolute() {
            return Err(ConfigError::WatchlistInvalid {
                index: number,
                message: format!("path must be absolute, got {:?}", entry.path),
            });
        }
        let added_at: Timestamp =
            entry
                .added_at
                .parse()
                .map_err(|error| ConfigError::WatchlistInvalid {
                    index: number,
                    message: format!("invalid added_at {:?}: {error}", entry.added_at),
                })?;

        watches.push(Watch {
            id: WatchId::from_hex(&entry.id).map_err(|error| ConfigError::WatchlistInvalid {
                index: number,
                message: error,
            })?,
            path: path.clone(),
            canonical_path: path,
            overrides: entry.overrides.clone(),
            added_at,
        });
    }
    Ok(watches)
}

/// Read the watchlist file. Treat a missing file as an empty watchlist.
pub fn load_watchlist(path: &Path) -> Result<Vec<Watch>, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_watchlist(&text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(ConfigError::Io(error)),
    }
}

/// Serializes writes to the watchlist file inside one process. Different processes still use
/// distinct temporary files, so their renames are last-writer-wins without clobbering a temp path.
static WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static WRITE_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Write the watchlist atomically: create a unique temporary file in the same directory, flush
/// it and its parent directory, then rename over the target. Delete the temporary file on failure.
pub fn write_watchlist(path: &Path, watches: &[Watch]) -> Result<(), ConfigError> {
    let content = serialize_watchlist(watches)?;
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let unique = format!(
        "{}-{}",
        std::process::id(),
        WRITE_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    );
    let temp = parent.join(format!("watchlist.tmp-{unique}"));

    let result = (|| -> Result<(), ConfigError> {
        let mut file = File::create(&temp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temp, path)?;
        if let Ok(directory) = File::open(parent) {
            let _ = directory.sync_all();
        }
        Ok(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}
