use super::{Brush, Button};
use crate::{Rect, text::Style};

/// Floating glass toolbar: bar placement, panel over up to three stacked rows,
/// group dividers and a hint line. Items are laid out by the caller inside
/// [`Toolbar::row`].
/// ```text
/// use stilra_ui_controls::{Rect, widgets::Toolbar};
/// let bar = Toolbar::bar(Rect::new(0, 0, 800, 600), 520);
/// assert_eq!((bar.y, bar.height), (528, Toolbar::HEIGHT));
/// assert_eq!(Toolbar::row(bar).height, Toolbar::ITEM);
/// ```
#[derive(Clone, Copy)]
pub struct Toolbar {
    rows: [Rect; 3],
}

impl Toolbar {
    /// Item height.
    pub const ITEM: i32 = 32;
    /// Bar height for one row of items.
    pub const HEIGHT: i32 = 48;
    /// Space between groups.
    pub const GAP: i32 = 12;
    const PAD: i32 = 8;

    /// Panel over `rows`; use empty rectangles for unused rows.
    pub fn new(rows: [Rect; 3]) -> Self {
        Self { rows }
    }

    /// Bar centered above the bottom edge of `bounds`, at most `width` wide.
    pub fn bar(bounds: Rect, width: i32) -> Rect {
        let width = width.min(bounds.width);

        Rect::new(
            bounds.x + (bounds.width - width) / 2,
            bounds.bottom() - 24 - Self::HEIGHT,
            width,
            Self::HEIGHT,
        )
    }

    /// Area for items inside `bar`.
    pub fn row(bar: Rect) -> Rect {
        bar.inset(Self::PAD)
    }

    pub fn covers(&self, x: i32, y: i32) -> bool {
        self.rows.iter().any(|row| row.contains(x, y))
    }

    pub fn paint(&self, brush: &mut Brush) {
        brush.stacked_popover(self.rows, 14, 8);
    }

    /// Group divider centered on `rect`'s left edge.
    pub fn divider(brush: &mut Brush, rect: Rect) {
        Button::toolbar_divider(brush, rect.x, rect);
    }

    /// One-line hint above `bar`.
    pub fn hint(brush: &mut Brush, bar: Rect, text: &str, style: Style) {
        let ink = brush.theme.text2;
        brush.label_at(text, style, bar.x + 12, bar.y - 22, ink);
    }
}
