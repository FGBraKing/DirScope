//! `watchlist.toml` 的读写、校验与原子写入。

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

/// 把内存中的清单写为 TOML。覆盖配置为默认值时不写入。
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

/// 从 TOML 文本解析清单。任何一条不合格都视作整份清单损坏。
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

/// 读取清单文件。文件不存在时视作空清单。
pub fn load_watchlist(path: &Path) -> Result<Vec<Watch>, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_watchlist(&text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(ConfigError::Io(error)),
    }
}

/// 原子写入清单：同目录临时文件、刷盘、改名覆盖。失败时删除临时文件。
pub fn write_watchlist(path: &Path, watches: &[Watch]) -> Result<(), ConfigError> {
    let content = serialize_watchlist(watches)?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let temp = parent.join(format!("watchlist.tmp-{}", std::process::id()));

    let result = (|| -> Result<(), ConfigError> {
        let mut file = File::create(&temp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temp, path)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}
