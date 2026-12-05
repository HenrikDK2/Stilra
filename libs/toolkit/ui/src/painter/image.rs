use crate::{Painter, Rect};

impl Painter<'_> {
    /// Blit tightly packed premultiplied ARGB pixels into a rounded logical rect.
    pub fn image(&mut self, rect: Rect, radius: i32, size: (usize, usize), pixels: &[u32]) {
        if rect.is_empty() || !self.clip.intersects(rect) {
            return;
        }

        let physical = rect.scaled(self.scale);
        let mask = self.shapes.rounded(
            physical.width,
            physical.height,
            self.scale.physical(radius),
            0,
        );
        self.canvas
            .blit_masked(pixels, size, physical.raster(), mask);
    }
}
