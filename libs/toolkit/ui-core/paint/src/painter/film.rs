//! Film-strip frame for video thumbnails, drawn at paint time in buffer pixels.

use stilra_raster::{Color, Mask};

use crate::{Painter, Rect, Rgba};

/// Band width as a fraction of the frame height.
const BAND: f64 = 0.17;
/// Narrowest band in physical pixels, so list-size frames keep two-pixel holes.
const MIN_BAND: f64 = 3.0;
/// Smallest physical frame height that still holds one sprocket hole.
const MIN_HEIGHT: i32 = 6;

struct Layout {
    outer: Rect,
    image: Rect,
    band: i32,
}

impl Painter<'_> {
    /// Frame `pixels` between two sprocket bands inside `frame`, keeping the image's
    /// aspect ratio. The holes are transparent, so the tile shows through. Returns
    /// `false`, drawing nothing, when the frame is below the legible minimum.
    pub fn film_frame(
        &mut self,
        frame: Rect,
        size: (usize, usize),
        pixels: &[u32],
        radius: i32,
        band: Rgba,
    ) -> bool {
        let Some(Layout {
            outer,
            image,
            band: width,
        }) = self.film_layout(frame, size)
        else {
            return false;
        };

        let mask = self.shapes.rounded(image.width, image.height, 0, 0);
        self.canvas.blit_masked(pixels, size, image.raster(), &mask);

        let radius = self.scale.physical(radius);
        let color = Color::from(band);

        for x in [outer.x, image.right()] {
            let strip = band_mask(outer, x - outer.x, width, radius);
            self.canvas.composite(&strip, x, outer.y, color);
        }

        true
    }

    fn film_layout(&self, frame: Rect, size: (usize, usize)) -> Option<Layout> {
        let frame = frame.scaled(self.scale);

        if size.0 == 0 || size.1 == 0 || frame.width <= 0 || frame.height <= 0 {
            return None;
        }

        let widest = (f64::from(frame.width.min(frame.height)) * BAND)
            .round()
            .max(MIN_BAND);
        let ratio = ((f64::from(frame.width) - 2.0 * widest) / size.0 as f64)
            .min(f64::from(frame.height) / size.1 as f64);
        let width = (size.0 as f64 * ratio).round() as i32;
        let height = (size.1 as f64 * ratio).round() as i32;

        if ratio <= 0.0 || width < 1 || height < MIN_HEIGHT {
            return None;
        }

        let band = ((f64::from(height) * BAND).round() as i32)
            .min(widest as i32)
            .max(MIN_BAND as i32);
        let outer = frame.place(width + 2 * band, height, 0.5, 0.5);
        let image = Rect::new(outer.x + band, outer.y, width, height);

        Some(Layout { outer, image, band })
    }
}

/// Coverage of one band, `offset` pixels into the frame: its rounded outline minus
/// evenly spaced rounded holes.
fn band_mask(outer: Rect, offset: i32, width: i32, radius: i32) -> Mask {
    let hole = if width >= 6 {
        width / 2
    } else {
        (width * 2 / 3).max(1)
    };
    let pitch = hole * 2;
    let count = (outer.height / pitch).max(1);
    let corner = (f64::from(hole) * 0.3).max(1.0);
    let frame = (f64::from(outer.width), f64::from(outer.height));
    let mut mask = Mask::default();

    mask.width = width as usize;
    mask.height = outer.height as usize;
    mask.pixels = Vec::with_capacity(mask.width * mask.height);

    for row in 0..outer.height {
        let y = f64::from(row) + 0.5;
        let slot = ((row * count) / outer.height).min(count - 1);
        let middle = (f64::from(slot) * 2.0 + 1.0) * frame.1 / (2.0 * f64::from(count));

        for column in 0..width {
            let x = f64::from(column) + 0.5;
            let shape = coverage((x + f64::from(offset), y), frame, f64::from(radius));
            let hole_x = x - f64::from(width - hole) / 2.0;
            let hole_y = y - (middle - f64::from(hole) / 2.0);
            let size = (f64::from(hole), f64::from(hole));
            let punched = coverage((hole_x, hole_y), size, corner);

            mask.pixels
                .push((shape * (1.0 - punched) * 255.0).round() as u8);
        }
    }

    mask
}

/// Antialiased coverage of `point`, relative to the top-left of a rounded rectangle.
fn coverage(point: (f64, f64), size: (f64, f64), radius: f64) -> f64 {
    let (half_w, half_h) = (size.0 / 2.0, size.1 / 2.0);
    let radius = radius.min(half_w).min(half_h);
    let qx = (point.0 - half_w).abs() - (half_w - radius);
    let qy = (point.1 - half_h).abs() - (half_h - radius);
    let distance = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;

    (0.5 - distance).clamp(0.0, 1.0)
}
