//! 虚拟化列表：只渲染可见范围内的行。

use ratatui::widgets::ListState;

/// 列表光标与滚动位置。
///
/// 光标与滚动偏移都由 ratatui 的 [`ListState`] 持有，`render` 直接把该状态交给
/// `List` 的 stateful 渲染，避免界面状态与渲染状态各存一份。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListView {
    state: ListState,
}

impl Default for ListView {
    fn default() -> Self {
        Self {
            state: ListState::default().with_selected(Some(0)),
        }
    }
}

impl ListView {
    /// 供 `List` 的 stateful 渲染使用的状态副本。
    pub fn state(&self) -> ListState {
        self.state
    }

    /// 当前选中的下标。
    pub fn cursor(&self) -> usize {
        self.state.selected().unwrap_or(0)
    }

    /// 可见范围的第一行。
    pub fn offset(&self) -> usize {
        self.state.offset()
    }

    /// 计算可见范围 `[start, end)`。
    pub fn visible_range(&self, len: usize, height: usize) -> (usize, usize) {
        let height = height.max(1);
        let start = self.offset().min(len.saturating_sub(1));
        let end = start.saturating_add(height).min(len);
        (start, end)
    }

    /// 移动光标到指定下标，并保证它可见。
    pub fn move_to(&mut self, index: usize, len: usize, height: usize) {
        if len == 0 {
            self.state.select(Some(0));
            *self.state.offset_mut() = 0;
            return;
        }
        let cursor = index.min(len - 1);
        let height = height.max(1);
        let offset = if cursor < self.offset() {
            cursor
        } else if cursor >= self.offset().saturating_add(height) {
            cursor.saturating_add(1).saturating_sub(height)
        } else {
            self.offset()
        };
        self.state.select(Some(cursor));
        *self.state.offset_mut() = offset.min(len.saturating_sub(1));
    }

    /// 上移或下移一行。
    pub fn move_by(&mut self, delta: isize, len: usize, height: usize) {
        if len == 0 {
            return;
        }
        let next = self.cursor() as isize + delta;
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

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::ListView;

    fn assert_cursor_visible(list: &ListView, len: usize, height: usize) {
        if len == 0 {
            assert_eq!(list.cursor(), 0);
            assert_eq!(list.offset(), 0);
            return;
        }
        let (start, end) = list.visible_range(len, height);
        assert!(
            start <= list.cursor() && list.cursor() < end,
            "cursor {} must be inside [{start}, {end}) for len {len}, height {height}",
            list.cursor()
        );
    }

    #[test]
    fn cursor_stays_visible_while_moving_through_many_rows() {
        let len = 10_000;
        let height = 20;
        let mut list = ListView::default();
        assert_cursor_visible(&list, len, height);
        for _ in 0..len + height {
            list.move_by(1, len, height);
            assert_cursor_visible(&list, len, height);
        }
        assert_eq!(list.cursor(), len - 1);
        assert_eq!(list.offset(), len - height);
        for _ in 0..len + height {
            list.move_by(-1, len, height);
            assert_cursor_visible(&list, len, height);
        }
        assert_eq!(list.cursor(), 0);
        assert_eq!(list.offset(), 0);
    }

    #[test]
    fn home_and_end_keep_cursor_visible() {
        let len = 10_000;
        let height = 20;
        let mut list = ListView::default();
        list.move_to(0, len, height);
        assert_cursor_visible(&list, len, height);
        list.move_to(len - 1, len, height);
        assert_cursor_visible(&list, len, height);
        list.move_to(0, len, height);
        assert_cursor_visible(&list, len, height);
    }

    #[test]
    fn visible_range_is_bounded_by_height_not_total_len() {
        let height = 20;
        let mut list = ListView::default();
        for len in [1, 100, 100_000] {
            list.move_to(len - 1, len, height);
            let (start, end) = list.visible_range(len, height);
            assert_eq!(end - start, height.min(len));
        }
    }
}
