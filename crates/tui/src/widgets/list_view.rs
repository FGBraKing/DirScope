//! Virtualized list: renders only rows in the visible range.

use ratatui::widgets::ListState;

/// List cursor and scroll position.
///
/// Both the cursor and scroll offset are held by ratatui's [`ListState`]; `render` passes this state directly to
/// the stateful rendering of `List`, avoiding separate copies of UI and render state.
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
    /// State copy used for `List`'s stateful rendering.
    pub fn state(&self) -> ListState {
        self.state
    }

    /// State for rendering an already sliced `[start, end)` window.
    ///
    /// Ratatui interprets `ListState` indices relative to the slice it renders: passing the
    /// global cursor/offset after virtualization clamps both into the slice and collapses the
    /// viewport to a single row. A fresh state rebases the cursor onto the slice instead.
    pub fn state_for_slice(&self, start: usize, end: usize) -> ListState {
        let cursor = self.cursor();
        let selected = (start..end).contains(&cursor).then_some(cursor - start);
        ListState::default().with_selected(selected)
    }

    /// Index of the current selection.
    pub fn cursor(&self) -> usize {
        self.state.selected().unwrap_or(0)
    }

    /// First row in the visible range.
    pub fn offset(&self) -> usize {
        self.state.offset()
    }

    /// Computes the visible range `[start, end)`.
    pub fn visible_range(&self, len: usize, height: usize) -> (usize, usize) {
        let height = height.max(1);
        let start = self.offset().min(len.saturating_sub(1));
        let end = start.saturating_add(height).min(len);
        (start, end)
    }

    /// Moves the cursor to the given index and ensures it is visible.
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

    /// Moves up or down one row.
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

    /// Pages through the list.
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
