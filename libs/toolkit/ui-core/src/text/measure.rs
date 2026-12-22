//! Sizes of text, found without drawing it.

use super::{Label, Style, Text, fit::line_end, label, shaper};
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
