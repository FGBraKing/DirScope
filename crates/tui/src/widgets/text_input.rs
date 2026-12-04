//! 单行文本输入，支持 UTF-8、左右移动、Home/End、退格、删除与粘贴。

use crossterm::event::{KeyCode, KeyEvent};

/// 单行文本输入状态。
#[derive(Clone, Debug, Default)]
pub struct TextInput {
    /// 当前文本。
    pub value: String,
    /// 光标位置，按 Unicode 标量计数。
    pub cursor: usize,
}

impl TextInput {
    /// 新建空输入。
    pub fn new() -> Self {
        Self::default()
    }

    /// 按字符收集，返回光标两侧的字节位置，供渲染切分。
    pub fn cursor_byte(&self) -> usize {
        self.value
            .char_indices()
            .nth(self.cursor)
            .map(|(index, _)| index)
            .unwrap_or(self.value.len())
    }

    /// 处理一个按键，返回是否修改了内容。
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

    /// 粘贴文本，在当前光标处插入。
    pub fn paste(&mut self, text: &str) {
        let byte = self.cursor_byte();
        self.value.insert_str(byte, text);
        self.cursor += text.chars().count();
    }
}
