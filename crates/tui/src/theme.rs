//! Color theme: five roles, handling NO_COLOR, --no-color, and display.color.

use dirscope_core::service::ColorMode;
use ratatui::style::{Color, Modifier, Style};

/// Theme roles.
#[derive(Clone, Copy, Debug)]
pub enum Role {
    /// Normal text.
    Normal,
    /// Selected row.
    Selected,
    /// Title.
    Title,
    /// Warning.
    Warning,
    /// Estimated value.
    Estimated,
}

/// Theme. With colors disabled, all roles use the terminal default.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    color: bool,
}

impl Theme {
    /// Builds a theme from display preferences and command-line switches.
    /// `cli_color == false` means `--no-color` was passed; `NO_COLOR` is read here.
    pub fn new(preferences: &dirscope_core::service::DisplayPreferences, cli_color: bool) -> Self {
        Self::from_settings(
            preferences.color,
            cli_color,
            std::env::var_os("NO_COLOR").is_some(),
        )
    }

    /// Pure-function combination rule, making it easy to test all three switches.
    ///
    /// Any of `display.color = never`, command-line `--no-color`, or `NO_COLOR` disables color.
    pub fn from_settings(mode: ColorMode, cli_color: bool, no_color_env: bool) -> Self {
        let enabled = match mode {
            ColorMode::Never => false,
            ColorMode::Auto | ColorMode::Always => cli_color,
        } && !no_color_env;
        Self { color: enabled }
    }

    /// Colorless theme for snapshot tests.
    pub fn plain() -> Self {
        Self { color: false }
    }

    /// Whether color is enabled.
    pub fn enabled(&self) -> bool {
        self.color
    }

    /// Returns the style for a role.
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
        // Default (auto) uses color on a color-capable terminal.
        assert!(Theme::from_settings(ColorMode::Auto, true, false).enabled());
        // display.color = never disables color.
        assert!(!Theme::from_settings(ColorMode::Never, true, false).enabled());
        // --no-color disables color even if the configuration requests always.
        assert!(!Theme::from_settings(ColorMode::Always, false, false).enabled());
        // NO_COLOR disables color even if the configuration requests always.
        assert!(!Theme::from_settings(ColorMode::Always, true, true).enabled());
        // Color stays disabled when both explicit disable mechanisms are present.
        assert!(!Theme::from_settings(ColorMode::Always, false, true).enabled());
        // auto does not colorize when the output is not a terminal (cli_color = false).
        assert!(!Theme::from_settings(ColorMode::Auto, false, false).enabled());
    }

    #[test]
    fn plain_theme_has_no_style() {
        assert_eq!(Theme::plain().style(Role::Title), Style::default());
        assert_eq!(Theme::plain().style(Role::Selected), Style::default());
    }
}
