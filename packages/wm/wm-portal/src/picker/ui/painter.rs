//! Picker drawing context: the toolkit painter plus the text cache and theme
//! every picker widget reads. Shapes, lines and clipping come from
//! [`stilra_ui::Painter`] through `Deref`.
use std::ops::{Deref, DerefMut};
use stilra_ui::{Brush, Rect, Rgba, Scale, Shapes, Text, Theme, text::Style};

pub struct Painter<'a> {
    pub ui: stilra_ui::Painter<'a>,
    pub text: &'a mut Text,
    pub theme: &'a Theme,
}

pub use stilra_ui::interact::State;

impl<'a> Deref for Painter<'a> {
    type Target = stilra_ui::Painter<'a>;

    fn deref(&self) -> &Self::Target {
        &self.ui
    }
}

impl DerefMut for Painter<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ui
    }
}

impl<'a> Painter<'a> {
    /// Painter over a buffer of tightly packed pixels for a surface of logical `size` at `scale`.
    pub fn new(
        pixels: &'a mut [u32],
        (size, scale): ((i32, i32), Scale),
        shapes: &'a mut Shapes,
        text: &'a mut Text,
        theme: &'a Theme,
    ) -> Self {
        Self {
            ui: stilra_ui::Painter::new(pixels, size, scale, shapes),
            text,
            theme,
        }
    }
}

impl<'a> Painter<'a> {
    /// Bundle for toolkit widgets.
    pub fn brush(&mut self) -> Brush<'_, 'a> {
        Brush::new(&mut self.ui, &mut *self.text, self.theme)
    }

    pub fn clip(&mut self, rect: Rect) {
        self.ui.set_clip(rect);
    }

    // Inherent so callers may pass `self.theme` colors while borrowing `self`.
    pub fn fill(&mut self, rect: Rect, radius: i32, rgba: Rgba) {
        self.ui.fill(rect, radius, rgba);
    }

    pub fn ring(&mut self, rect: Rect, radius: i32, width: i32, rgba: Rgba) {
        self.ui.ring(rect, radius, width, rgba);
    }

    pub fn label(&mut self, text: &str, style: Style, x: i32, y: i32, rgba: Rgba) {
        let scale = self.ui.scale();
        let at = (scale.physical(x), scale.physical(y));
        let style = style.scaled(scale);

        self.text.draw(&mut self.ui.canvas, text, style, at, rgba);
    }

    pub fn label_centered(&mut self, text: &str, style: Style, area: Rect, rgba: Rgba) {
        let scale = self.ui.scale();
        let (center_x, _) = area.center();
        let y = area.y + (area.height - style.line()) / 2;
        let at = (scale.physical(center_x), scale.physical(y));

        self.text
            .draw_centered(&mut self.ui.canvas, text, style.scaled(scale), at, rgba);
    }

    /// Wrapped paragraph; returns the height used.
    pub fn paragraph(
        &mut self,
        text: &str,
        style: Style,
        area: Rect,
        max_lines: usize,
        rgba: Rgba,
    ) -> i32 {
        let scale = self.ui.scale();
        let style = style.scaled(scale);
        let used = self.text.draw_wrapped(
            &mut self.ui.canvas,
            text,
            style,
            (area.scaled(scale), max_lines),
            rgba,
        );

        scale.logical_ceil(used)
    }

    /// 2 px focus outline, 2 px outside the widget.
    pub fn focus_ring(&mut self, rect: Rect, radius: i32) {
        self.ui.focus_ring(rect, radius, self.theme);
    }

    /// Source-over tint of the hover overlay.
    pub fn hover(&mut self, rect: Rect, radius: i32) {
        self.ui.hover(rect, radius, self.theme);
    }
}
