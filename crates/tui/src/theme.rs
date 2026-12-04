//! 颜色主题：五种角色，处理 NO_COLOR 与 display.color。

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
#[derive(Clone, Debug)]
pub struct Theme {
    color: bool,
}

impl Theme {
    /// 按颜色配置构造主题。
    pub fn new(color: bool) -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some();
        Self {
            color: color && !no_color,
        }
    }

    /// 无颜色主题，供快照测试使用。
    pub fn plain() -> Self {
        Self { color: false }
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
