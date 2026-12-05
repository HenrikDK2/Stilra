use crate::{Brush, Rect, text::Style};

use super::TextEdit;

impl TextEdit {
    /// Paint a focused field with its selection or caret.
    ///
    /// ```ignore
    /// edit.paint_field(brush, row.inset(3), Style::new(13, 500));
    /// ```
    pub fn paint_field(&self, brush: &mut Brush, field: Rect, style: Style) {
        let value = self.value();
        let selection = self.selection();
        let left = brush
            .text
            .measure(&value[..selection.start], style)
            .min(field.width - 12);
        let right = brush
            .text
            .measure(&value[..selection.end], style)
            .min(field.width - 12);
        brush.painter.fill(field, 6, brush.theme.focus);
        brush.painter.fill(field.inset(1), 5, brush.theme.popover);
        brush.painter.fill(
            Rect::new(
                field.x + 6 + left,
                field.y + 4,
                (right - left).max(1),
                field.height - 8,
            ),
            0,
            brush.theme.soft,
        );
        brush.label_left(value, style, field.inset(6), brush.theme.text1);
    }
}
