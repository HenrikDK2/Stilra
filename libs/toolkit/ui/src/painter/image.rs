use stilra_raster::{Pyramid, Region};

use crate::{Painter, Rect};

/// Center an aspect-fit image of the given pixel size inside a logical frame.
pub fn image_bounds(frame: Rect, size: (usize, usize)) -> Rect {
    if frame.is_empty() || size.0 == 0 || size.1 == 0 {
        return Rect::new(frame.x, frame.y, 0, 0);
    }

    let scale = (frame.width as f64 / size.0 as f64).min(frame.height as f64 / size.1 as f64);
    let width = (size.0 as f64 * scale).round() as i32;
    let height = (size.1 as f64 * scale).round() as i32;

    frame.place(width, height, 0.5, 0.5)
}

impl Painter<'_> {
    /// Center the whole image within the frame, preserving its aspect ratio.
    pub fn image_fit(&mut self, frame: Rect, radius: i32, size: (usize, usize), pixels: &[u32]) {
        self.image(image_bounds(frame, size), radius, size, pixels);
    }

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
            .blit_masked(pixels, size, physical.raster(), &mask);
    }

    /// Blend a premultiplied image into a logical rectangle with uniform opacity.
    pub fn image_opacity(&mut self, rect: Rect, size: (usize, usize), pixels: &[u32], opacity: u8) {
        if !rect.is_empty() && self.clip.intersects(rect) {
            self.canvas.blit_premultiplied_opacity(
                pixels,
                size,
                rect.scaled(self.scale).raster(),
                opacity,
            );
        }
    }

    /// Blend `region` of a premultiplied image over a rectangle in buffer pixels, filtered:
    /// enlargements interpolate and large reductions average through `pyramid`.
    pub fn image_region(
        &mut self,
        area: Rect,
        region: Region,
        (size, pixels): ((usize, usize), &[u32]),
        pyramid: &mut Pyramid,
        opacity: u8,
    ) {
        if !area.is_empty() {
            pyramid.blit(
                &mut self.canvas,
                (pixels, size),
                region,
                area.raster(),
                opacity,
            );
        }
    }
}
