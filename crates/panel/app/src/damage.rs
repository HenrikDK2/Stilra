use crate::widgets::{Kind, Rail, Rect};
use std::ops::Range;

/// Dirty bit zero represents the entire surface. Child bits include the focus outline.
pub fn bounds(index: usize, rail: &Rail, width: i32, height: i32) -> Rect {
    if index == 0 {
        return Rect::new(0, 0, width, height);
    }
    let widget = &rail.widgets[index - 1];
    let rect = widget.rect.inset(-4);
    let left = if matches!(widget.kind, Kind::Dock(..)) {
        0
    } else {
        rect.x.clamp(0, width)
    };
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
