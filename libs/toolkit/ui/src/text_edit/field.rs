use crate::{Brush, Rect, Rgba, Scale, Text, text::Style};

use super::TextEdit;

impl TextEdit {
    /// Place or extend a selection at a field-relative pointer position.
    pub fn select_at(
        &mut self,
        text: &mut Text,
        style: Style,
        (area, scale): (Rect, Scale),
        x: i32,
        clicks: u8,
    ) {
        if clicks >= 3 {
            self.select_all();
            return;
        }

        let target = scale.physical(x) - scale.physical(area.x) + self.scroll.get();
        let mut left = 0;
        let mut right = self.value.len();

        while left < right {
            let middle = self.value.floor_char_boundary(left + (right - left) / 2);
            let next = middle
                + self.value[middle..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8);
            let mut measure = |end| {
                text.label(&self.value[..end], style, area.height, scale)
                    .map_or(0, |label| label.advance())
            };

            let boundary = i64::from(measure(middle)) + i64::from(measure(next));

            if 2 * i64::from(target) < boundary {
                right = middle;
            } else {
                left = next;
            }
        }

        if clicks == 2 {
            self.select_word(left);
        } else {
            self.move_to(left, clicks == 0);
        }
    }

    /// Paint a focused field with its selection and caret.
    ///
    /// ```ignore
    /// edit.paint_field(brush, row.inset(3), Style::new(13, 500));
    /// ```
    pub fn paint_field(&self, brush: &mut Brush, field: Rect, style: Style) {
        self.paint_form_field(brush, field, style, true);
    }

    /// Paint a form field with its focused or idle border and text.
    ///
    /// ```
    /// # fn draw(edit: &stilra_ui::TextEdit, brush: &mut stilra_ui::Brush, area: stilra_ui::Rect) {
    /// edit.paint_form_field(brush, area, stilra_ui::text::Style::new(14, 500), false);
    /// # }
    /// ```
    pub fn paint_form_field(&self, brush: &mut Brush, field: Rect, style: Style, focused: bool) {
        let border = if focused {
            brush.theme.focus
        } else {
            brush.theme.track
        };
        brush.frame(field, 6, brush.theme.popover, Some(border));
        self.paint_content(brush, field.inset(6), style, focused, "");
    }

    /// Paint editable content inside a caller-provided frame.
    pub fn paint_content(
        &self,
        brush: &mut Brush,
        area: Rect,
        style: Style,
        focused: bool,
        placeholder: &str,
    ) {
        let clip = brush.painter.clip();

        if area.is_empty() || !clip.intersects(area) {
            return;
        }

        let scale = brush.painter.scale();
        let value = self.value();
        let mut advance = |end| {
            brush
                .text
                .label(&value[..end], style, area.height, scale)
                .map_or(0, |label| label.advance())
        };

        let cursor = advance(self.cursor);
        let (_, width) = scale.physical_span(area.x, area.width);
        let limit = (width - scale.physical(2)).max(0);
        let scroll = self.scroll.get().min(cursor).max(cursor - limit);
        self.scroll.set(scroll);
        let caret_x = area.x + scale.logical_ceil(cursor - scroll);
        let caret = caret_rect(area, caret_x);
        self.caret.set(focused.then_some(caret));
        brush.painter.set_clip(clip.intersection(area));

        let selection = self.selection();

        if focused && !selection.is_empty() {
            let left = scale.logical_ceil((advance(selection.start) - scroll).max(0));
            let right = scale.logical_ceil((advance(selection.end) - scroll).max(0));
            let highlight = Rect::new(area.x + left, caret.y, right - left, caret.height);
            brush.painter.fill(highlight, 0, brush.theme.soft);
        }

        if value.is_empty() {
            brush.label_left(placeholder, style, area, brush.theme.text3);
        } else if let Some(label) = brush.text.label(value, style, area.height, scale) {
            label.draw_left(
                &mut brush.painter.canvas,
                area,
                scroll,
                brush.theme.text1,
                scale,
            );
        }

        if focused && self.caret_visible {
            paint_caret(brush, caret, brush.theme.focus);
        }

        brush.painter.set_clip(clip);
    }
}

pub(crate) fn caret_rect(area: Rect, x: i32) -> Rect {
    Rect::new(x, area.y + area.height / 5, 1, (area.height * 3 / 5).max(1))
}

pub(crate) fn paint_caret(brush: &mut Brush, caret: Rect, color: Rgba) {
    brush.painter.fill(caret, 0, color);
}
