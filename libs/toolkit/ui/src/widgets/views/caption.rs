use crate::Rect;
use stilra_ui_core::widgets::caption::{
    COLLAPSED_LINES, INSET, LINE, PAD, STYLE, fade, paint_line, paint_pill, widest, wrap_lines,
};

use super::{Brush, ItemSelection};

impl ItemSelection {
    /// Paint the focused tile's caption over the tiles below it: one pill behind every line
    /// of the full name, easing between the two-line label (`progress` 0) and the full name
    /// (`progress` 1). Both texts cross-fade.
    pub(super) fn expanded_caption(
        self,
        brush: &mut Brush,
        name: &str,
        label: Rect,
        progress: f32,
    ) {
        let width = (label.width - 2 * INSET).max(0);
        let first = Rect::new(label.x + INSET, label.y, width, LINE);
        let scale = brush.painter.scale();
        let lines = wrap_lines(brush.text, name, width, scale);
        let shown = lines.len().max(1) as i32;
        let collapsed = shown.min(COLLAPSED_LINES as i32) * LINE;
        let height = collapsed + (((shown * LINE - collapsed) as f32) * progress).round() as i32;
        let strength = self.opacity().max(progress);
        let ink = brush.theme.text1;
        let end = brush.text.line_end(name, STYLE, first, scale);
        let head = &name[..end];
        let tail = name[end..].trim_start();
        let mut wide = widest(brush, name, &lines, width);

        if progress < 1.0 {
            let short = paint_line(brush, head, first, ink, false)
                .max(paint_line(brush, tail, first, ink, false));
            wide = short + (((wide - short) as f32) * progress).round() as i32;
        }

        let pill = Rect::new(
            label.x + (label.width - wide - 2 * INSET) / 2,
            label.y - PAD,
            wide + 2 * INSET,
            height + 2 * PAD,
        );
        paint_pill(brush.painter, brush.theme, pill, strength);

        if progress < 1.0 {
            let faded = fade(ink, 1.0 - progress);
            paint_line(brush, head, first, faded, true);

            if !tail.is_empty() {
                paint_line(brush, tail, first.offset(0, LINE), faded, true);
            }
        }

        for (index, line) in lines.iter().enumerate() {
            let row = first.offset(0, index as i32 * LINE);
            paint_line(brush, &name[line.clone()], row, fade(ink, progress), true);
        }
    }
}
