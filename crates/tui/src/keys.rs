//! Helpers for key matching and routing.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Whether the key is a quit key: q or Ctrl-C.
pub fn is_quit(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('q') || is_ctrl_c(key)
}

/// Whether the key is Ctrl-C.
pub fn is_ctrl_c(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
}

/// Whether the key moves up.
pub fn is_up(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::Up | KeyCode::Char('k'))
}

/// Whether the key moves down.
pub fn is_down(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::Down | KeyCode::Char('j'))
}

/// Whether to jump to the first list row.
pub fn is_home(key: &KeyEvent) -> bool {
    key.code == KeyCode::Home
}

/// Whether to jump to the last list row.
pub fn is_end(key: &KeyEvent) -> bool {
    key.code == KeyCode::End
}

/// Whether the key is enter/confirm.
pub fn is_enter(key: &KeyEvent) -> bool {
    matches!(
        key.code,
        KeyCode::Enter | KeyCode::Right | KeyCode::Char('l')
    )
}

/// Whether the key returns to the parent directory.
pub fn is_back(key: &KeyEvent) -> bool {
    matches!(
        key.code,
        KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h')
    )
}

/// Whether the key toggles breadcrumb selection in the explorer.
pub fn is_breadcrumb(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('b')
}
