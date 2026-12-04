//! 虚拟化列表：只渲染可见范围内的行。

/// 列表光标与滚动位置。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListView {
    /// 当前选中的下标。
    pub cursor: usize,
    /// 可见范围的第一行。
    pub offset: usize,
}

impl ListView {
    /// 计算可见范围 `[start, end)`。
    pub fn visible_range(&self, len: usize, height: usize) -> (usize, usize) {
        let height = height.max(1);
        let start = self.offset.min(len.saturating_sub(1));
        let end = start.saturating_add(height).min(len);
        (start, end)
    }

    /// 移动光标到指定下标，并保证它可见。
    pub fn move_to(&mut self, index: usize, len: usize, height: usize) {
        if len == 0 {
            self.cursor = 0;
            self.offset = 0;
            return;
        }
        self.cursor = index.min(len - 1);
        let height = height.max(1);
        if self.cursor < self.offset {
            self.offset = self.cursor;
        } else if self.cursor >= self.offset + height {
            self.offset = self.cursor + 1 - height;
        }
    }

    /// 上移或下移一行。
    pub fn move_by(&mut self, delta: isize, len: usize, height: usize) {
        if len == 0 {
            return;
        }
        let next = self.cursor as isize + delta;
        if next < 0 {
            self.move_to(0, len, height);
        } else {
            self.move_to(next as usize, len, height);
        }
    }

    /// 翻页。
    pub fn move_page(&mut self, forward: bool, len: usize, height: usize) {
        let page = height.max(1) as isize;
        self.move_by(if forward { page } else { -page }, len, height);
    }
}
