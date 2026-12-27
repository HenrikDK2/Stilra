//! Sizes of text, found without drawing it.

use super::{Label, Style, Text, cache::Lru, fit::line_end, label, shaper, shaper::Shaper};
use crate::Rect;
use stilra_scale::Scale;

impl Text {
    /// Byte length of the longest prefix of `text` (at most 96 characters, at
    /// least one) whose label fits `rect`'s width.
    pub fn line_end(
        &mut self,
        text: &str,
        style: impl Into<Style>,
        rect: Rect,
        scale: impl Into<Scale>,
    ) -> usize {
        self.sync_fonts();

        let scale = scale.into();
        let style = style.into().at(rect.height, scale);

        line_end(
            &mut self.shaper,
            &mut self.ends,
            text,
            style,
            scale.physical(rect.width),
        )
    }

    /// Advance width of one line in buffer pixels. Draws nothing: text that is measured and
    /// not shown costs no label.
    pub fn measure(&mut self, text: &str, style: Style) -> i32 {
        self.sync_fonts();

        let Self {
            shaper,
            labels,
            widths,
            ..
        } = self;
        let text = shaper::visible_window(text);

        *widths.get_or_insert_with(style, text, || match labels.get(style, text) {
            Some(label) => label.as_ref().map_or(0, Label::advance),
            None => shaper
                .with_layout(text, style, |layout| label::advance(layout.measure(text)))
                .unwrap_or(0),
        })
    }
}

impl Text {
    /// At most `max_lines` lines of `width` buffer pixels; the last is ellipsized.
    pub fn wrap(&mut self, text: &str, style: Style, width: i32, max_lines: usize) -> &[String] {
        self.sync_fonts();

        Self::wrapped(
            &mut self.shaper,
            &mut self.wraps,
            text,
            style,
            width,
            max_lines,
        )
    }

    pub(super) fn wrapped<'a>(
        shaper: &mut Shaper,
        wraps: &'a mut Lru<(Style, i32, usize), Vec<String>>,
        text: &str,
        style: Style,
        width: i32,
        max_lines: usize,
    ) -> &'a [String] {
        wraps.get_or_insert_with((style, width, max_lines), text, || {
            shaper
                .with_layout(text, style, |layout| {
                    layout.wrap(text, width as f32, max_lines)
                })
                .unwrap_or_default()
        })
    }

    /// One line cut to `width` buffer pixels with an ellipsis. Copies the
    /// result; paint code should prefer [`Text::draw_ellipsized`].
    pub fn ellipsize(&mut self, text: &str, style: Style, width: i32) -> String {
        self.wrap(text, style, width, 1)
            .first()
            .cloned()
            .unwrap_or_default()
    }
}
