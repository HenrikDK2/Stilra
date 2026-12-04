use crate::widgets::{Rail, Rect};
use std::ops::Range;

/// Dirty bit zero represents the entire surface. Child bits include the focus outline.
pub fn bounds(
    index: usize,
    rail: &Rail,
    width: i32,
    height: i32,
    drawer: Option<crate::drawer::Layout>,
) -> Rect {
    if index == 0 {
        return Rect::new(0, 0, width, height);
    }

    let rect = if index > rail.widgets.len() {
        let Some(layout) = drawer else {
            return Rect::default();
        };

        match index - rail.widgets.len() {
            1 => Rect::new(80, 0, 332, height),
            2 => layout.header,
            3 => layout.calendar,
            i => layout.controls[i - 4].inset(-2),
        }
    } else {
        rail.widgets[index - 1].paint_bounds()
    };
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
