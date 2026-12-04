use crate::widgets::{Rail, Rect};
use std::ops::Range;

/// Dirty bit zero represents the entire surface. Child bits include the focus outline.
pub fn bounds(index: usize, rail: &Rail, width: i32, height: i32) -> Rect {
    if index == 0 {
        return Rect::new(0, 0, width, height);
    }

    if index == rail.widgets.len() + 1 {
        let month = crate::paint::drawer::calendar_bounds(
            height,
            panel_protocol::panel::wm_panel_v1::Origin::Clock,
        );
        let left = month.x.min(width);
        let top = month.y.max(0);
        return Rect::new(left, top, width - left, height - top);
    }

    let rect = rail.widgets[index - 1].paint_bounds();
    let left = rect.x.clamp(0, width);
    let top = rect.y.clamp(0, height);
    let right = (rect.x + rect.w).clamp(left, width);
    let bottom = (rect.y + rect.h).clamp(top, height);

    Rect::new(left, top, right - left, bottom - top)
}

pub fn rows(rect: Rect, scale: usize, stride: usize) -> impl Iterator<Item = Range<usize>> {
    let top = rect.y as usize * scale;
    let bottom = (rect.y + rect.h) as usize * scale;

    (top..bottom).map(move |row| {
        let start = row * stride + rect.x as usize * scale;
        start..start + rect.w as usize * scale
    })
}
