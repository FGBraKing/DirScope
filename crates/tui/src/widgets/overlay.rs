//! 弹层容器的辅助计算。

use ratatui::layout::Rect;

/// 在给定区域内居中一个指定大小的矩形。
pub fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}
