//! Wrapped paragraph painting in buffer pixels.

use super::{Style, Text, shaper};
use crate::{Rect, Rgba};
use stilra_raster::Canvas;

pub(crate) struct Paragraph {
    pub area: Rect,
    pub max_lines: usize,
}

impl Text {
    /// Wrapped paragraph of at most `max_lines` inside `area` (buffer pixels);
    /// returns the height used.
    pub fn draw_wrapped(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        style: Style,
        bounds: (Rect, usize),
        rgba: Rgba,
    ) -> i32 {
        let (area, max_lines) = bounds;

        self.paint_paragraph(canvas, text, style, Paragraph { area, max_lines }, rgba)
    }

    pub(crate) fn paint_paragraph(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        style: Style,
        paragraph: Paragraph,
        rgba: Rgba,
    ) -> i32 {
        let Paragraph { area, max_lines } = paragraph;
        self.sync_fonts();
        let Self {
            shaper,
            labels,
            wraps,
            ..
        } = self;
        let lines = Self::wrapped(shaper, wraps, text, style, area.width, max_lines);

        for (row, line) in lines.iter().enumerate() {
            let line = shaper::visible_window(line);
            let label = labels.get_or_insert_with(style, line, || shaper.shape(line, style));

            if let Some(label) = label {
                label.draw_at(canvas, (area.x, area.y + row as i32 * style.line()), rgba);
            }
        }

        lines.len() as i32 * style.line()
    }
}

#[cfg(test)]
mod tests;
