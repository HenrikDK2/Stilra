//! Picker drawing context: the toolkit painter plus the text cache and theme
//! every picker widget reads. Shapes, lines and clipping come from
//! [`stilra_ui::Painter`] through `Deref`.
use std::ops::{Deref, DerefMut};
use stilra_ui::{Rect, Rgba, Shapes, Text, Theme, text::Style};

pub struct Painter<'a> {
    pub ui: stilra_ui::Painter<'a>,
    pub text: &'a mut Text,
    pub theme: &'a Theme,
}

/// Interaction flags a widget is drawn in; independent, so plain bools.
#[expect(clippy::struct_excessive_bools, reason = "independent widget flags")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub hover: bool,
    pub focus: bool,
    pub selected: bool,
    pub disabled: bool,
}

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
    /// Painter over a `size` buffer of tightly packed pixels at scale 1.
    pub fn new(
        pixels: &'a mut [u32],
        size: (i32, i32),
        shapes: &'a mut Shapes,
        text: &'a mut Text,
        theme: &'a Theme,
    ) -> Self {
        Self {
            ui: stilra_ui::Painter::new(pixels, size, 1, shapes),
            text,
            theme,
        }
    }
}

impl Painter<'_> {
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
        self.text
            .draw(&mut self.ui.canvas, text, style, (x, y), rgba);
    }

    pub fn label_centered(&mut self, text: &str, style: Style, area: Rect, rgba: Rgba) {
        let (center_x, _) = area.center();
        let y = area.y + (area.height - style.line()) / 2;

        self.text
            .draw_centered(&mut self.ui.canvas, text, style, (center_x, y), rgba);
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
        self.text
            .draw_wrapped(&mut self.ui.canvas, text, style, (area, max_lines), rgba)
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
