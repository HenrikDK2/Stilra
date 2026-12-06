use super::{Brush, Button};
use crate::{IconKind, Rect, interact::State, text::Style};

/// A labeled control that expands or collapses the adjacent content.
/// ```
/// # use stilra_ui::{Brush, Rect, interact::State, widgets::Disclosure};
/// # fn draw(brush: &mut Brush, row: Rect) {
/// Disclosure::new(row, "Details", true).paint(brush, State::default());
/// # }
/// ```
pub struct Disclosure<'a> {
    row: Rect,
    label: &'a str,
    expanded: bool,
}

impl<'a> Disclosure<'a> {
    pub fn new(row: Rect, label: &'a str, expanded: bool) -> Self {
        Self {
            row,
            label,
            expanded,
        }
    }

    pub fn paint(&self, brush: &mut Brush, state: State) {
        let theme = brush.theme;

        let icon = if self.expanded {
            IconKind::ChevronUp
        } else {
            IconKind::ChevronDown
        };
        let leading = Rect::new(self.row.x, self.row.y, 18, self.row.height);
        let text = Rect::new(
            self.row.x + 22,
            self.row.y,
            (self.row.width - 22).max(0),
            self.row.height,
        );
        let tile = Button::tile(self.row, theme.card).radius(8).focus_gap(0);
        tile.hover(brush, state);
        brush.painter.glyph(1, icon, leading, 13, theme.text2);
        brush.label_left(self.label, Style::new(13, 500), text, theme.text2);
        tile.focus(brush, state);
    }
}
