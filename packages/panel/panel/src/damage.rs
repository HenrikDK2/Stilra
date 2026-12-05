use crate::widgets::Rail;
use stilra_ui::Rect;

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
            // Reserved: the drawer header slot, kept so slot numbers stay stable.
            2 => Rect::default(),
            3 => layout.detail,
            i => layout.controls[i - 4].inset(-2),
        }
    } else {
        rail.widgets[index - 1].paint_bounds()
    };
    let left = rect.x.clamp(0, width);
    let top = rect.y.clamp(0, height);
    let right = (rect.x + rect.width).clamp(left, width);
    let bottom = (rect.y + rect.height).clamp(top, height);

    Rect::new(left, top, right - left, bottom - top)
}
