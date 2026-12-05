//! 颜色主题：五种角色，处理 NO_COLOR、--no-color 与 display.color。

use dirscope_core::service::ColorMode;
use ratatui::style::{Color, Modifier, Style};

/// 主题角色。
#[derive(Clone, Copy, Debug)]
pub enum Role {
    /// 普通文本。
    Normal,
    /// 选中行。
    Selected,
    /// 标题。
    Title,
    /// 警告。
    Warning,
    /// 估算值。
    Estimated,
}

/// 主题。无颜色时全部使用终端默认色。
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    color: bool,
}

impl Theme {
    /// 按展示偏好与命令行开关构造主题。
    /// `cli_color` 为 false 表示传了 `--no-color`；`NO_COLOR` 在这里读取。
    pub fn new(preferences: &dirscope_core::service::DisplayPreferences, cli_color: bool) -> Self {
        Self::from_settings(
            preferences.color,
            cli_color,
            std::env::var_os("NO_COLOR").is_some(),
        )
    }

    /// 纯函数形式的组合规则，便于测试三种开关的组合。
    ///
    /// `display.color = never`、命令行 `--no-color` 与 `NO_COLOR` 任一生效即不着色。
    pub fn from_settings(mode: ColorMode, cli_color: bool, no_color_env: bool) -> Self {
        let enabled = match mode {
            ColorMode::Never => false,
            ColorMode::Auto | ColorMode::Always => cli_color,
        } && !no_color_env;
        Self { color: enabled }
    }

    /// 无颜色主题，供快照测试使用。
    pub fn plain() -> Self {
        Self { color: false }
    }

    /// 是否启用颜色。
    pub fn enabled(&self) -> bool {
        self.color
    }

    /// 返回一个角色的样式。
    pub fn style(&self, role: Role) -> Style {
        if !self.color {
            return Style::default();
        }
        match role {
            Role::Normal => Style::default(),
            Role::Selected => Style::default()
                .bg(Color::DarkGray)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
            Role::Title => Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
            Role::Warning => Style::default().fg(Color::Yellow),
            Role::Estimated => Style::default().fg(Color::Magenta),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_mode_combines_with_cli_and_env_switches() {
        // 默认（auto）在有颜色终端上着色。
        assert!(Theme::from_settings(ColorMode::Auto, true, false).enabled());
        // display.color = never 关闭颜色。
        assert!(!Theme::from_settings(ColorMode::Never, true, false).enabled());
        // --no-color 关闭颜色，即使配置要求 always。
        assert!(!Theme::from_settings(ColorMode::Always, false, false).enabled());
        // NO_COLOR 关闭颜色，即使配置要求 always。
        assert!(!Theme::from_settings(ColorMode::Always, true, true).enabled());
        // 两个显式关闭手段同时存在时仍然关闭。
        assert!(!Theme::from_settings(ColorMode::Always, false, true).enabled());
        // 非终端（cli_color = false）的 auto 不着色。
        assert!(!Theme::from_settings(ColorMode::Auto, false, false).enabled());
    }

    #[test]
    fn plain_theme_has_no_style() {
        assert_eq!(Theme::plain().style(Role::Title), Style::default());
        assert_eq!(Theme::plain().style(Role::Selected), Style::default());
    }
}
