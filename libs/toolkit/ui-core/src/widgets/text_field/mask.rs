use crate::{Brush, Rect, TextEdit, TextStorage, text_edit::field::caret_rect};

use super::TextField;

impl TextField<'_> {
    pub(super) fn paint_mask(
        &self,
        brush: &mut Brush,
        hit: Rect,
        area: Rect,
        edit: &TextEdit<impl TextStorage>,
        focused: bool,
    ) {
        let clip = brush.painter.clip();

        if area.is_empty() || !clip.intersects(area) {
            return;
        }

        brush.painter.set_clip(clip.intersection(area));

        let value = edit.value();
        let position = |bytes| value[..bytes].chars().count();
        let cursor = position(edit.cursor());
        let selection = edit.selection();
        let count = value.chars().count();

        let dot = self.dot;
        let gap = (dot * 3 / 4).max(1);
        let stride = dot + gap;
        let origin = area.x + gap / 2;
        let fit = ((area.width - gap / 2 - 1) / stride).max(0) as usize;
        let hidden = edit.scroll_mask(cursor, fit);
        let visible = (count - hidden).min(fit);
        let caret = caret_rect(area, origin + (cursor - hidden) as i32 * stride);

        let left = position(selection.start)
            .saturating_sub(hidden)
            .min(visible);
        let right = position(selection.end).saturating_sub(hidden).min(visible);

        if focused && right > left {
            let highlight = Rect::new(
                origin + left as i32 * stride,
                caret.y,
                (right - left) as i32 * stride,
                caret.height,
            );
            brush.painter.fill(highlight, 0, brush.theme.soft);
        }

        for slot in 0..visible {
            let x = origin + slot as i32 * stride + gap / 2;
            let size = if slot + 1 == visible && cursor == count && self.pop < 1.0 {
                (dot as f32 * (0.4 + 0.6 * self.pop)).round() as i32
            } else {
                dot
            };
            let inset = (dot - size) / 2;
            let y = area.y + (area.height - dot) / 2;
            brush.painter.fill(
                Rect::new(x + inset, y + inset, size, size),
                size / 2,
                brush.theme.text1,
            );
        }

        edit.paint_edit_caret(brush, caret, focused);
        edit.mask_geometry(hit, origin, stride, hidden);
        brush.painter.set_clip(clip);
    }
}
