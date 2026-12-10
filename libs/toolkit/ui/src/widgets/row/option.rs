use super::Row;
use crate::{Rect, widgets::Brush};

impl Row<'_> {
    /// Card with a soft fill and accent outline when active, a pointer tint
    /// and dimmed text when disabled.
    pub(super) fn paint_option(&self, brush: &mut Brush) {
        let enabled = self.option == Some(true);
        let row = self.rect;
        let theme = brush.theme;
        let fill = if self.active { theme.soft } else { theme.card };
        let ink = if enabled { theme.text1 } else { theme.text3 };
        brush.painter.fill(row, 8, fill);

        if enabled {
            brush.tint(row, 8, theme.text1, self.hover);
        }

        if self.active {
            brush.painter.ring(row, 8, 1, theme.accent);
        }

        let inner = row.inset(8);
        let line = |y, height| Rect { y, height, ..inner };
        brush.label_left(self.text, self.style, line(inner.y, 14), ink);
        brush.label_left(self.detail, self.detail_style, line(inner.y + 15, 14), ink);
    }
}
