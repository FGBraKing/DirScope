//! Single-line text input with UTF-8 support, left/right movement, Home/End, backspace, delete, and paste.

use crossterm::event::{KeyCode, KeyEvent};

/// State for single-line text input.
#[derive(Clone, Debug, Default)]
pub struct TextInput {
    /// Current text.
    pub value: String,
    /// Cursor position, counted in Unicode scalars.
    pub cursor: usize,
}

impl TextInput {
    /// Creates an empty input.
    pub fn new() -> Self {
        Self::default()
    }

    /// Counts by character and returns the byte position at the cursor for rendering splits.
    pub fn cursor_byte(&self) -> usize {
        self.value
            .char_indices()
            .nth(self.cursor)
            .map(|(index, _)| index)
            .unwrap_or(self.value.len())
    }

    /// Handles one key press and returns whether the contents changed.
    pub fn handle_key(&mut self, key: &KeyEvent) -> bool {
        match key.code {
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .contains(crossterm::event::KeyModifiers::CONTROL) =>
            {
                let byte = self.cursor_byte();
                self.value.insert(byte, ch);
                self.cursor += 1;
                true
            }
            KeyCode::Backspace => {
                if self.cursor == 0 {
                    return false;
                }
                self.cursor -= 1;
                let byte = self.cursor_byte();
                self.value.remove(byte);
                true
            }
            KeyCode::Delete => {
                let byte = self.cursor_byte();
                if byte >= self.value.len() {
                    return false;
                }
                self.value.remove(byte);
                true
            }
            KeyCode::Left => {
                let changed = self.cursor > 0;
                self.cursor = self.cursor.saturating_sub(1);
                changed
            }
            KeyCode::Right => {
                let changed = self.cursor < self.value.chars().count();
                if changed {
                    self.cursor += 1;
                }
                changed
            }
            KeyCode::Home => {
                let changed = self.cursor != 0;
                self.cursor = 0;
                changed
            }
            KeyCode::End => {
                let end = self.value.chars().count();
                let changed = self.cursor != end;
                self.cursor = end;
                changed
            }
            _ => false,
        }
    }

    /// Pastes text at the current cursor position.
    pub fn paste(&mut self, text: &str) {
        let byte = self.cursor_byte();
        self.value.insert_str(byte, text);
        self.cursor += text.chars().count();
    }
}
