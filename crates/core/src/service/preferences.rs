//! Display preferences: derived from `AppConfig` and shared by command-line and terminal interfaces.

use std::time::Duration;

use crate::accounting::overview::SizeBasis;
use crate::config::app_config::{AppConfig, parse_duration};
use crate::config::format::Units;

/// Color selection. Explicit disabling methods (`--no-color`, `NO_COLOR`) always take precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    /// Automatic: the display layer decides whether to colorize.
    Auto,
    /// Always colorize, but still respect explicit disabling methods.
    Always,
    /// Never colorize.
    Never,
}

/// A fully resolved set of display preferences.
///
/// The configuration has already been validated; missing values fall back to configuration defaults, so the display layer only handles enums and durations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayPreferences {
    /// Size basis.
    pub size_basis: SizeBasis,
    /// Unit system.
    pub units: Units,
    /// Number of decimal places.
    pub precision: u8,
    /// Whether to show relative times.
    pub relative_time: bool,
    /// Snapshot staleness threshold.
    pub stale_after: Duration,
    /// Color selection.
    pub color: ColorMode,
}

impl DisplayPreferences {
    /// Build display preferences from the application configuration.
    pub fn from_config(config: &AppConfig) -> Self {
        let display = &config.display;
        Self {
            size_basis: match display.size_basis.as_str() {
                "logical" => SizeBasis::Logical,
                _ => SizeBasis::Allocated,
            },
            units: match display.units.as_str() {
                "decimal" => Units::Decimal,
                _ => Units::Binary,
            },
            precision: display.precision.min(3),
            relative_time: display.relative_time,
            stale_after: parse_duration(&display.stale_after)
                .unwrap_or_else(|| Duration::from_secs(24 * 3600)),
            color: match display.color.as_str() {
                "always" => ColorMode::Always,
                "never" => ColorMode::Never,
                _ => ColorMode::Auto,
            },
        }
    }
}

impl Default for DisplayPreferences {
    fn default() -> Self {
        Self::from_config(&AppConfig::default())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::*;

    #[test]
    fn display_preferences_follow_all_display_keys() {
        let mut config = AppConfig::default();
        config.display.size_basis = "logical".to_owned();
        config.display.units = "decimal".to_owned();
        config.display.precision = 0;
        config.display.relative_time = false;
        config.display.stale_after = "30m".to_owned();
        config.display.color = "never".to_owned();

        let prefs = DisplayPreferences::from_config(&config);
        assert_eq!(prefs.size_basis, SizeBasis::Logical);
        assert_eq!(prefs.units, Units::Decimal);
        assert_eq!(prefs.precision, 0);
        assert!(!prefs.relative_time);
        assert_eq!(prefs.stale_after, Duration::from_secs(30 * 60));
        assert_eq!(prefs.color, ColorMode::Never);
    }

    #[test]
    fn display_preferences_fall_back_to_defaults() {
        let mut config = AppConfig::default();
        config.display.size_basis = "unknown".to_owned();
        config.display.units = "unknown".to_owned();
        config.display.color = "unknown".to_owned();
        config.display.stale_after = "not a duration".to_owned();

        let prefs = DisplayPreferences::from_config(&config);
        assert_eq!(prefs.size_basis, SizeBasis::Allocated);
        assert_eq!(prefs.units, Units::Binary);
        assert_eq!(prefs.color, ColorMode::Auto);
        assert_eq!(prefs.stale_after, Duration::from_secs(24 * 3600));
    }
}
