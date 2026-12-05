//! 键位判定与路由辅助。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// 是否为退出键：q 或 Ctrl-C。
pub fn is_quit(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('q') || is_ctrl_c(key)
}

/// 是否为 Ctrl-C。
pub fn is_ctrl_c(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
}

/// 是否为向上移动。
pub fn is_up(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::Up | KeyCode::Char('k'))
}

/// 是否为向下移动。
pub fn is_down(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::Down | KeyCode::Char('j'))
}

/// 是否跳到列表首行。
pub fn is_home(key: &KeyEvent) -> bool {
    key.code == KeyCode::Home
}

/// 是否跳到列表末行。
pub fn is_end(key: &KeyEvent) -> bool {
    key.code == KeyCode::End
}

/// 是否为进入/确认。
pub fn is_enter(key: &KeyEvent) -> bool {
    matches!(
        key.code,
        KeyCode::Enter | KeyCode::Right | KeyCode::Char('l')
    )
}

/// 是否为返回父目录。
pub fn is_back(key: &KeyEvent) -> bool {
    matches!(
        key.code,
        KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h')
    )
}
