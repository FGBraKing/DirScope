//! Structure, default values, loading, and validation of `config.toml`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use super::{ConfigError, ConfigWarning};

/// Application configuration.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Scan configuration.
    pub scan: ScanConfig,
    /// Exclusion configuration.
    pub exclude: ExcludeConfig,
    /// Refresh configuration.
    pub refresh: RefreshConfig,
    /// History configuration.
    pub history: HistoryConfig,
    /// Display configuration.
    pub display: DisplayConfig,
    /// Storage configuration.
    pub storage: StorageConfig,
    /// Top-N file configuration.
    pub top_files: TopFilesConfig,
}

impl AppConfig {
    /// Runtime refresh interval; `None` when scheduled refresh is disabled.
    pub fn refresh_interval(&self) -> Option<Duration> {
        if self.refresh.schedule == "never" {
            None
        } else {
            parse_duration(&self.refresh.schedule).filter(|duration| !duration.is_zero())
        }
    }
}

/// Scan configuration.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct ScanConfig {
    /// 0 means use the built-in default.
    pub jobs: usize,
    /// Whether to include hidden entries.
    pub include_hidden: bool,
    /// The MVP supports only false.
    pub follow_symlinks: bool,
    /// Whether to stay within a single file system.
    pub same_filesystem: bool,
    /// Whether to deduplicate hard links.
    pub dedupe_hardlinks: bool,
}

/// Exclusion configuration.
#[derive(Clone, Debug, Deserialize, Default)]
#[serde(default)]
pub struct ExcludeConfig {
    /// Global exclusion rules.
    pub patterns: Vec<String>,
}

/// Refresh configuration.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct RefreshConfig {
    /// Whether to scan automatically at startup.
    pub on_startup: bool,
    /// `never` or a duration such as `5m` (ADR-0017).
    pub schedule: String,
}

/// Lower bound of `history.retain` (ADR-0021).
pub const MIN_HISTORY_RETAIN: u32 = 2;
/// Upper bound of `history.retain` (ADR-0021).
pub const MAX_HISTORY_RETAIN: u32 = 20;

/// History configuration.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct HistoryConfig {
    /// History is always enabled; only `true` is accepted.
    pub enabled: bool,
    /// Number of snapshots kept per watch, including the current one (ADR-0021).
    pub retain: u32,
}

/// Display configuration.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct DisplayConfig {
    /// allocated or logical.
    pub size_basis: String,
    /// binary or decimal.
    pub units: String,
    /// 0 to 3.
    pub precision: u8,
    /// Whether to show relative times.
    pub relative_time: bool,
    /// Stale threshold, such as 24h.
    pub stale_after: String,
    /// auto, always, or never.
    pub color: String,
}

/// Storage configuration.
#[derive(Clone, Debug, Deserialize, Default)]
#[serde(default)]
pub struct StorageConfig {
    /// Data directory; the platform default is used when omitted.
    pub data_dir: Option<PathBuf>,
}

/// Top-N file configuration (ADR-0020).
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct TopFilesConfig {
    /// Number of largest direct files retained per directory.
    pub count: usize,
}

impl Default for TopFilesConfig {
    fn default() -> Self {
        Self {
            count: crate::scan::policy::DEFAULT_TOP_FILES,
        }
    }
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            jobs: 0,
            include_hidden: true,
            follow_symlinks: false,
            same_filesystem: true,
            dedupe_hardlinks: true,
        }
    }
}

impl Default for RefreshConfig {
    fn default() -> Self {
        Self {
            on_startup: false,
            schedule: "5m".to_owned(),
        }
    }
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            retain: 5,
        }
    }
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            size_basis: "allocated".to_owned(),
            units: "binary".to_owned(),
            precision: 1,
            relative_time: true,
            stale_after: "24h".to_owned(),
            color: "auto".to_owned(),
        }
    }
}

/// Table of known key paths, used to warn about unknown keys.
fn known_keys() -> BTreeSet<&'static str> {
    [
        "scan.jobs",
        "scan.include_hidden",
        "scan.follow_symlinks",
        "scan.same_filesystem",
        "scan.dedupe_hardlinks",
        "exclude.patterns",
        "refresh.on_startup",
        "refresh.schedule",
        "history.enabled",
        "history.retain",
        "display.size_basis",
        "display.units",
        "display.precision",
        "display.relative_time",
        "display.stale_after",
        "display.color",
        "storage.data_dir",
        "top_files.count",
    ]
    .into_iter()
    .collect()
}

/// Collect full key paths of unknown keys. Warn only; do not fail.
pub fn collect_unknown_keys(text: &str) -> Vec<ConfigWarning> {
    let Ok(root) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let known = known_keys();
    let sections = [
        "scan",
        "exclude",
        "refresh",
        "history",
        "display",
        "storage",
        "top_files",
    ];
    let mut warnings = Vec::new();
    for (name, value) in &root {
        if !sections.contains(&name.as_str()) {
            warnings.push(ConfigWarning {
                key: name.clone(),
                message: format!("unknown config key {name}; ignored"),
            });
            continue;
        }
        let toml::Value::Table(table) = value else {
            continue;
        };
        for key in table.keys() {
            let path = format!("{name}.{key}");
            if !known.contains(path.as_str()) {
                warnings.push(ConfigWarning {
                    key: path.clone(),
                    message: format!("unknown config key {path}; ignored"),
                });
            }
        }
    }
    warnings.sort_by(|a, b| a.key.cmp(&b.key));
    warnings
}

/// Validate configuration values.
pub fn validate(config: &AppConfig) -> Result<Vec<ConfigWarning>, ConfigError> {
    let mut warnings = Vec::new();
    if config.scan.follow_symlinks {
        return Err(ConfigError::InvalidValue {
            key: "scan.follow_symlinks".to_owned(),
            message: "MVP only supports false".to_owned(),
        });
    }
    if config.scan.jobs > crate::scan::policy::MAX_JOBS {
        return Err(ConfigError::InvalidValue {
            key: "scan.jobs".to_owned(),
            message: format!(
                "must be between 0 and {} (0 uses the built-in default)",
                crate::scan::policy::MAX_JOBS
            ),
        });
    }
    if config.top_files.count == 0 || config.top_files.count > crate::scan::policy::MAX_TOP_FILES {
        return Err(ConfigError::InvalidValue {
            key: "top_files.count".to_owned(),
            message: format!(
                "must be between 1 and {}",
                crate::scan::policy::MAX_TOP_FILES
            ),
        });
    }
    if config.refresh.on_startup {
        warnings.push(ConfigWarning {
            key: "refresh.on_startup".to_owned(),
            message: "startup scanning is not supported in the MVP; value ignored".to_owned(),
        });
    }
    if config.refresh.schedule != "never"
        && parse_duration(&config.refresh.schedule).is_none_or(|duration| duration.is_zero())
    {
        return Err(ConfigError::InvalidValue {
            key: "refresh.schedule".to_owned(),
            message: "must be 'never' or a positive duration such as 5m".to_owned(),
        });
    }
    if !config.history.enabled {
        warnings.push(ConfigWarning {
            key: "history.enabled".to_owned(),
            message: "history is always enabled; value ignored".to_owned(),
        });
    }
    if !(MIN_HISTORY_RETAIN..=MAX_HISTORY_RETAIN).contains(&config.history.retain) {
        return Err(ConfigError::InvalidValue {
            key: "history.retain".to_owned(),
            message: format!("must be between {MIN_HISTORY_RETAIN} and {MAX_HISTORY_RETAIN}"),
        });
    }
    for (key, valid) in [
        (
            "display.size_basis",
            matches!(config.display.size_basis.as_str(), "allocated" | "logical"),
        ),
        (
            "display.units",
            matches!(config.display.units.as_str(), "binary" | "decimal"),
        ),
        (
            "display.color",
            matches!(config.display.color.as_str(), "auto" | "always" | "never"),
        ),
    ] {
        if !valid {
            return Err(ConfigError::InvalidValue {
                key: key.to_owned(),
                message: "unsupported value".to_owned(),
            });
        }
    }
    if config.display.precision > 3 {
        return Err(ConfigError::InvalidValue {
            key: "display.precision".to_owned(),
            message: "must be between 0 and 3".to_owned(),
        });
    }
    if parse_duration(&config.display.stale_after).is_none_or(|d| d.is_zero()) {
        return Err(ConfigError::InvalidValue {
            key: "display.stale_after".to_owned(),
            message: "must be a positive duration such as 24h or 30m".to_owned(),
        });
    }
    for pattern in &config.exclude.patterns {
        globset::Glob::new(pattern).map_err(|error| ConfigError::InvalidValue {
            key: "exclude.patterns".to_owned(),
            message: format!("invalid pattern {pattern:?}: {error}"),
        })?;
    }
    Ok(warnings)
}

/// Parse strings such as `24h`, `30m`, and `1h30m` into durations.
/// Units: `s`, `m`, `h`, `d`; they can be combined and are summed in order of appearance.
pub fn parse_duration(text: &str) -> Option<Duration> {
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut seconds = 0_u64;
    let mut parsed_any = false;
    while index < bytes.len() {
        let start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if start == index || index == bytes.len() {
            return None;
        }
        let value: u64 = text[start..index].parse().ok()?;
        let unit = bytes[index];
        index += 1;
        let multiplier = match unit {
            b's' => 1,
            b'm' => 60,
            b'h' => 60 * 60,
            b'd' => 24 * 60 * 60,
            _ => return None,
        };
        seconds = seconds.checked_add(value.checked_mul(multiplier)?)?;
        parsed_any = true;
    }
    parsed_any.then(|| Duration::from_secs(seconds))
}

/// Convert a byte offset into 1-based lineno/columno.
fn line_column(text: &str, offset: usize) -> (usize, usize) {
    let prefix = &text[..text.len().min(offset)];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, column)
}

/// Load configuration from text content, returning the configuration and warnings.
pub fn load_config(
    text: &str,
    path: &Path,
) -> Result<(AppConfig, Vec<ConfigWarning>), ConfigError> {
    let config: AppConfig = toml::from_str(text).map_err(|error| {
        let (line, column) = error
            .span()
            .map(|span| line_column(text, span.start))
            .unwrap_or((1, 1));
        ConfigError::Syntax {
            path: path.to_path_buf(),
            line,
            column,
            message: error.to_string(),
        }
    })?;
    let mut warnings = collect_unknown_keys(text);
    warnings.extend(validate(&config)?);
    Ok((config, warnings))
}

/// Load configuration from a file; return defaults when the file does not exist.
pub fn load_config_file(path: &Path) -> Result<(AppConfig, Vec<ConfigWarning>), ConfigError> {
    match fs::read_to_string(path) {
        Ok(text) => load_config(&text, path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok((AppConfig::default(), Vec::new()))
        }
        Err(error) => Err(ConfigError::Io(error)),
    }
}
