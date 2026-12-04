//! Dialog frame: centered glass panel on a scrim, with header separator.
use super::{brush::wash, geom::Rect, painter::Painter};

pub const DIALOG_RADIUS: i32 = 20;

/// Largest dialog that leaves `margin` around it inside a `width` x `height` surface.
pub fn frame(surface_width: i32, surface_height: i32, wanted: (i32, i32), margin: i32) -> Rect {
    let width = wanted.0.min(surface_width - 2 * margin).max(1);
    let height = wanted.1.min(surface_height - 2 * margin).max(1);

    Rect::new(0, 0, surface_width, surface_height).place(width, height, 0.5, 0.5)
}

impl Painter<'_> {
    /// Opaque-enough glass: popover tint and a border.
    pub fn dialog(&mut self, rect: Rect) {
        self.fill(rect, DIALOG_RADIUS, self.theme.popover);
        self.ring(rect, DIALOG_RADIUS, 1, self.theme.border);
    }

    pub fn separator(&mut self, rect: Rect) {
        self.brush
            .line(&mut self.canvas, rect, self.theme.separator);
    }
}

/// Dims every pixel with `rgba` before the dialog draws.
pub fn scrim(pixels: &mut [u32], rgba: u32) {
    wash(pixels, rgba);
}
