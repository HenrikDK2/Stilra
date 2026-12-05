//! Drawing context shared by every widget: canvas, shape brush, text, theme.
use super::{
    brush::Brush,
    geom::Rect,
    text::{Style, Text},
    theme::Theme,
};

use stilra_raster::Canvas;

pub struct Painter<'a> {
    pub canvas: Canvas<'a>,
    pub brush: &'a mut Brush,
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

impl Painter<'_> {
    pub fn clip(&mut self, rect: Rect) {
        self.canvas.set_clip(rect.raster());
    }

    pub fn fill(&mut self, rect: Rect, radius: i32, rgba: u32) {
        self.brush.fill(&mut self.canvas, rect, radius, rgba);
    }

    pub fn ring(&mut self, rect: Rect, radius: i32, width: i32, rgba: u32) {
        self.brush.ring(&mut self.canvas, rect, radius, width, rgba);
    }

    pub fn label(&mut self, text: &str, style: Style, x: i32, y: i32, rgba: u32) {
        self.text.draw(&mut self.canvas, text, style, (x, y), rgba);
    }

    pub fn label_centered(&mut self, text: &str, style: Style, area: Rect, rgba: u32) {
        let (center_x, _) = area.center();
        let y = area.y + (area.height - style.line()) / 2;

        self.text
            .draw_centered(&mut self.canvas, text, style, (center_x, y), rgba);
    }

    /// Wrapped paragraph; returns the height used.
    pub fn paragraph(
        &mut self,
        text: &str,
        style: Style,
        area: Rect,
        max_lines: usize,
        rgba: u32,
    ) -> i32 {
        let lines = self.text.wrap(text, style, area.width, max_lines);

        for (row, line) in lines.iter().enumerate() {
            self.label(
                line,
                style,
                area.x,
                area.y + row as i32 * style.line(),
                rgba,
            );
        }

        lines.len() as i32 * style.line()
    }

    /// 2 px accent-text outline, 2 px outside the widget.
    pub fn focus_ring(&mut self, rect: Rect, radius: i32) {
        let outer = rect.inset(-4);

        self.ring(outer, radius + 4, 2, self.theme.focus);
    }

    /// Source-over tint of the hover overlay.
    pub fn hover(&mut self, rect: Rect, radius: i32) {
        self.fill(rect, radius, self.theme.hover);
    }
}
