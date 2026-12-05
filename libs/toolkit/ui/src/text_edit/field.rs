use crate::{Brush, Rect, text::Style};

use super::TextEdit;

impl TextEdit {
    /// Paint a focused field with its selection or caret.
    ///
    /// ```ignore
    /// edit.paint_field(brush, row.inset(3), Style::new(13, 500));
    /// ```
    pub fn paint_field(&self, brush: &mut Brush, field: Rect, style: Style) {
        self.paint_field_with_limit(brush, field, style, true, field.width - 12);
    }

    pub(crate) fn paint_form_field(
        &self,
        brush: &mut Brush,
        field: Rect,
        style: Style,
        focused: bool,
    ) {
        self.paint_field_with_limit(brush, field, style, focused, (field.width - 12).max(0));
    }

    fn paint_field_with_limit(
        &self,
        brush: &mut Brush,
        field: Rect,
        style: Style,
        focused: bool,
        limit: i32,
    ) {
        let value = self.value();

        let border = if focused {
            brush.theme.focus
        } else {
            brush.theme.track
        };
        brush.painter.fill(field, 6, border);
        brush.painter.fill(field.inset(1), 5, brush.theme.popover);

        if focused {
            let selection = self.selection();
            let left = brush
                .text
                .measure(&value[..selection.start], style)
                .min(limit);
            let right = brush
                .text
                .measure(&value[..selection.end], style)
                .min(limit);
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
        }

        brush.label_left(value, style, field.inset(6), brush.theme.text1);
    }
}
