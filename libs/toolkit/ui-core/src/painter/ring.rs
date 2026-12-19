//! Draw rounded outlines without retaining their empty interiors.
use super::{Color, Painter, Rect, Rgba};

impl Painter<'_> {
    /// Ring `width` logical pixels wide inside the rounded `rect`.
    pub fn ring(&mut self, rect: Rect, radius: i32, width: i32, rgba: Rgba) {
        if rgba.alpha == 0
            || width <= 0
            || rect.width <= 2 * width
            || rect.height <= 2 * width
            || !self.clip.intersects(rect)
        {
            return;
        }

        self.ring_pixels(
            rect.scaled(self.scale),
            self.scale.physical(radius),
            self.scale.physical(width),
            rgba,
        );
    }

    pub fn ring_pixels(&mut self, rect: Rect, radius: i32, width: i32, rgba: Rgba) {
        if rgba.alpha == 0 || width <= 0 || rect.width <= 0 || rect.height <= 0 {
            return;
        }
        // Coverage exists only in the four corner squares and along the edges
        // between them; blend those disjoint parts so the empty interior is
        // never scanned. Rects too small for that are blended whole.
        let corner = radius.max(width) + 1;
        let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
        let packed = crate::shapes::pack_ring(w, h, corner, width);
        let edge = if packed { width } else { width + 1 };
        let clip = self.clip.scaled(self.scale);
        let whole = [rect];
        let split = [
            Rect::new(x + corner, y, w - 2 * corner, edge),
            Rect::new(x + corner, y + h - edge, w - 2 * corner, edge),
            Rect::new(x, y + corner, edge, h - 2 * corner),
            Rect::new(x + w - edge, y + corner, edge, h - 2 * corner),
            Rect::new(x, y, corner, corner),
            Rect::new(x + w - corner, y, corner, corner),
            Rect::new(x, y + h - corner, corner, corner),
            Rect::new(x + w - corner, y + h - corner, corner, corner),
        ];
        let small = w <= 2 * corner || h <= 2 * corner;
        let color = Color::from(rgba);
        let parts: &[Rect] = if small {
            &whole
        } else if packed {
            self.canvas.set_clip(clip.raster());
            for edge in &split[..4] {
                self.canvas.fill_rect(edge.raster(), color);
            }
            &split[4..]
        } else {
            &split
        };

        let mut visible = parts
            .iter()
            .map(|&part| (part, part.intersection(clip)))
            .filter(|(_, clipped)| !clipped.is_empty())
            .peekable();

        if visible.peek().is_none() {
            return;
        }

        let mask = self.shapes.rounded(rect.width, rect.height, radius, width);

        for (part, clipped) in visible {
            self.canvas.set_clip(clipped.raster());
            // Anchor each corner to its original position, even when clipped.
            let left = if packed && part.x != x {
                x + w - 2 * corner
            } else {
                x
            };
            let top = if packed && part.y != y {
                y + h - 2 * corner
            } else {
                y
            };
            self.canvas.composite(&mask, left, top, color);
        }

        self.canvas.set_clip(clip.raster());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Shapes;

    #[test]
    fn zero_width_ring_draws_nothing() {
        let mut pixels = vec![0u32; 32 * 32];
        let mut shapes = Shapes::default();
        let mut painter = Painter::new(&mut pixels, (32, 32), 1, &mut shapes);
        painter.ring(Rect::new(2, 2, 28, 28), 6, 0, Rgba::opaque(255, 255, 255));
        assert!(pixels.iter().all(|&pixel| pixel == 0));
    }
}
