mod motion;
use super::{Brush, Button};
use crate::{IconKind, Rect, interact::State, text::Style};
pub use motion::DisclosureMotion;

/// A labeled control that expands or collapses the adjacent content.
/// ```
/// # use stilra_ui_controls::{Brush, Rect, interact::State, widgets::Disclosure};
/// # fn draw(brush: &mut Brush, row: Rect) {
/// Disclosure::new(row, "Details", true).paint(brush, State::default());
/// # }
/// ```
pub struct Disclosure<'a> {
    row: Rect,
    label: &'a str,
    amount: f32,
}

impl<'a> Disclosure<'a> {
    pub fn new(row: Rect, label: &'a str, expanded: bool) -> Self {
        Self {
            row,
            label,
            amount: f32::from(expanded),
        }
    }

    pub fn open_amount(mut self, amount: f32) -> Self {
        self.amount = amount.clamp(0., 1.);
        self
    }

    pub fn paint(&self, brush: &mut Brush, state: State) {
        let theme = brush.theme;

        let icon = IconKind::disclosure_chevron(self.amount);
        let ink = theme.text2.lerp(theme.accent_text, self.amount);
        let leading = Rect::new(self.row.x, self.row.y, 18, self.row.height);
        let text = Rect::new(
            self.row.x + 22,
            self.row.y,
            (self.row.width - 22).max(0),
            self.row.height,
        );
        let tile = Button::tile(self.row, theme.card).radius(8).focus_gap(0);
        tile.hover(brush, state);
        brush.painter.glyph(1, icon, leading, 13, ink);
        brush.label_left(
            self.label,
            Style::new(13, 500),
            text,
            theme.text2.lerp(theme.text1, self.amount),
        );
        tile.focus(brush, state);
    }
}

/// A leading disclosure and the branch guides beneath its icon. The whole
/// parent row is the activation target, including the reserved leading slot.
#[derive(Clone, Copy)]
pub struct TreeRow {
    cell: Rect,
}

impl TreeRow {
    pub fn new(cell: Rect) -> Self {
        Self { cell }
    }

    /// Keep icons aligned even on leaves without a disclosure.
    pub fn content(self) -> Rect {
        let cell = self.cell;
        Rect::from_edges(cell.x + 32, cell.y, cell.right(), cell.bottom())
    }

    /// Turn one chevron as the rows appear.
    pub fn disclosure(self, brush: &mut Brush, amount: f32) {
        let area = self.cell.place(32, 32, 0., 0.5);
        brush.painter.glyph(
            0,
            IconKind::tree_chevron(amount),
            area,
            16,
            brush.theme.text2,
        );
    }

    /// Draw an elbow and the guides for ancestors with more siblings.
    /// Cap visual indentation to leave room for a readable label.
    pub fn branch(self, brush: &mut Brush, depth: usize, continuing: u64, last: bool) -> Rect {
        let cell = self.cell;
        let x = self.content().x + 10;
        let step = 24;
        let levels = ((cell.right() - x - 76) / step).clamp(0, 63) as usize;
        let level = depth.min(levels);
        let mut ink = brush.theme.text2;
        ink.alpha = 96;
        for i in 0..level {
            if continuing & (1 << i) != 0 {
                brush
                    .painter
                    .line(Rect::new(x + i as i32 * step, cell.y, 1, cell.height), ink);
            }
        }
        let x = x + level as i32 * step;
        let y = cell.center().1;
        let bottom = if last { y + 1 } else { cell.bottom() };
        brush
            .painter
            .line(Rect::from_edges(x, cell.y, x + 1, bottom), ink);
        brush.painter.line(Rect::new(x + 1, y, 16, 1), ink);
        Rect::from_edges(x + step, cell.y, cell.right(), cell.bottom())
    }
}
