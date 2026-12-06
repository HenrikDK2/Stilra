use crate::{Painter, Rect, Rgba, Text, text::Style};

impl Painter<'_> {
    /// One line of `text` centered in `rect`, shrunk to fit its height.
    pub fn label(
        &mut self,
        text: &mut Text,
        value: &str,
        style: impl Into<Style>,
        rect: Rect,
        rgba: Rgba,
    ) {
        if let Some(label) = text.label(value, style, rect.height, self.scale) {
            label.draw(&mut self.canvas, rect, rgba, self.scale);
        }
    }

    /// Like [`Painter::label`], cut with an ellipsis to `rect`'s width.
    pub fn label_ellipsized(
        &mut self,
        text: &mut Text,
        value: &str,
        style: impl Into<Style>,
        rect: Rect,
        rgba: Rgba,
    ) {
        self.label_padded(text, value, style, (rect, 0), rgba);
    }

    /// Like [`Painter::label_ellipsized`], but starting at `rect`'s left edge instead
    /// of centered: titles and captions beside an icon.
    pub fn label_left(
        &mut self,
        text: &mut Text,
        value: &str,
        style: impl Into<Style>,
        rect: Rect,
        rgba: Rgba,
    ) {
        let scale = self.scale;

        if let Some(label) = text.ellipsized(value, style, rect, scale) {
            let width = scale.logical_ceil(label.width());
            let hugging = Rect::new(rect.x, rect.y, width, rect.height);

            label.draw(&mut self.canvas, hugging, rgba, scale);
        }
    }

    /// Like [`Painter::label_ellipsized`], but fitted to `rect` shrunk by
    /// `padding` on every side while centered in the whole `rect`.
    pub fn label_padded(
        &mut self,
        text: &mut Text,
        value: &str,
        style: impl Into<Style>,
        (rect, padding): (Rect, i32),
        rgba: Rgba,
    ) {
        if let Some(label) = text.ellipsized(value, style, rect.inset(padding), self.scale) {
            label.draw(&mut self.canvas, rect, rgba, self.scale);
        }
    }

    /// One line of `text` at its natural size, horizontally centered in
    /// `rect` and vertically by its line box (button captions).
    pub fn caption(&mut self, text: &mut Text, value: &str, style: Style, rect: Rect, rgba: Rgba) {
        let scale = self.scale;
        let (center_x, _) = rect.center();
        let top = rect.y + (rect.height - style.line()) / 2;

        if let Some(label) = text.label(value, style, style.px, scale) {
            let at = (
                scale.physical(center_x) - label.advance() / 2,
                scale.physical(top),
            );

            label.draw_at(&mut self.canvas, at, rgba);
        }
    }
}
