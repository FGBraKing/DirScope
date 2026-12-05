//! 展示偏好：从 `AppConfig` 派生，供命令界面与终端界面共用。

use std::time::Duration;

use crate::accounting::overview::SizeBasis;
use crate::config::app_config::{AppConfig, parse_duration};
use crate::config::format::Units;

/// 颜色的选择。显式的关闭手段（`--no-color`、`NO_COLOR`）始终优先。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    /// 自动：由展示层决定是否着色。
    Auto,
    /// 总是着色，但仍遵守显式的关闭手段。
    Always,
    /// 不着色。
    Never,
}

/// 一份已经解析好的展示偏好。
///
/// 配置已经校验过；这里对可能的缺省值按配置默认值回落，保证展示层只处理枚举与时长。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayPreferences {
    /// 大小口径。
    pub size_basis: SizeBasis,
    /// 单位制。
    pub units: Units,
    /// 小数位数。
    pub precision: u8,
    /// 是否显示相对时间。
    pub relative_time: bool,
    /// 快照陈旧阈值。
    pub stale_after: Duration,
    /// 颜色选择。
    pub color: ColorMode,
}

impl DisplayPreferences {
    /// 从应用配置构造展示偏好。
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
