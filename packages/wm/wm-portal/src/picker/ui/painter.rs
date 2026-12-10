//! Picker drawing context: the toolkit painter plus the text cache and theme
//! every picker widget reads. Shapes, lines and clipping come from
//! [`stilra_ui::Painter`] through `Deref`.
use std::ops::{Deref, DerefMut};
use stilra_ui::{Brush, Rgba, Scale, Shapes, Text, Theme, text::Style};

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
        self.ui.widgets(self.text, self.theme)
    }

    pub fn label(&mut self, text: &str, style: Style, x: i32, y: i32, rgba: Rgba) {
        self.brush().label_at(text, style, x, y, rgba);
    }
}
