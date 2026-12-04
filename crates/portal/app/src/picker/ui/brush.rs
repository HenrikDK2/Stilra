//! Filled and stroked rounded shapes with cached coverage masks.
use super::geom::Rect;
use shared_raster::{Canvas, Color, FillRule, Mask, Path};
use std::collections::HashMap;

/// Mask cache bound; past it the cache restarts.
const CACHE_LIMIT: usize = 128;

#[derive(Default)]
pub struct Brush {
    masks: HashMap<(i32, i32, i32, i32), Mask>,
}

impl Brush {
    fn mask(&mut self, width: i32, height: i32, radius: i32, ring: i32) -> &Mask {
        let key = (width, height, radius, ring);

        if !self.masks.contains_key(&key) && self.masks.len() >= CACHE_LIMIT {
            self.masks.clear();
        }

        self.masks.entry(key).or_insert_with(|| {
            let mut path = Path::new();

            path.rounded_rect(0., 0., width as f32, height as f32, [radius as f32; 4]);

            if ring > 0 {
                let inner = (radius - ring).max(0) as f32;

                path.rounded_rect(
                    ring as f32,
                    ring as f32,
                    (width - 2 * ring) as f32,
                    (height - 2 * ring) as f32,
                    [inner; 4],
                );
            }

            let mut mask = Mask::new(width as usize, height as usize);

            mask.fill(&path, FillRule::EvenOdd);

            mask
        })
    }

    pub fn fill(&mut self, canvas: &mut Canvas<'_>, rect: Rect, radius: i32, rgba: u32) {
        if rect.width > 0 && rect.height > 0 {
            let mask = self.mask(rect.width, rect.height, radius, 0);

            canvas.composite(mask, rect.x, rect.y, Color::from_rgba(rgba));
        }
    }

    /// Ring of `width` pixels inside `rect`.
    pub fn ring(
        &mut self,
        canvas: &mut Canvas<'_>,
        rect: Rect,
        radius: i32,
        width: i32,
        rgba: u32,
    ) {
        if rect.width > 2 * width && rect.height > 2 * width {
            let mask = self.mask(rect.width, rect.height, radius, width);

            canvas.composite(mask, rect.x, rect.y, Color::from_rgba(rgba));
        }
    }

    /// Dashed 1 px rectangle border.
    pub fn dashed(&mut self, canvas: &mut Canvas<'_>, rect: Rect, rgba: u32) {
        let color = Color::from_rgba(rgba);
        let (dash, gap) = (5, 3);

        let mut at = 0;

        while at < rect.width {
            let length = dash.min(rect.width - at) as u32;

            canvas.hairline(rect.x + at, rect.y, length, false, color);
            canvas.hairline(rect.x + at, rect.bottom() - 1, length, false, color);
            at += dash + gap;
        }

        let mut at = 0;

        while at < rect.height {
            let length = dash.min(rect.height - at) as u32;

            canvas.hairline(rect.x, rect.y + at, length, true, color);
            canvas.hairline(rect.right() - 1, rect.y + at, length, true, color);
            at += dash + gap;
        }
    }

    /// Diagonal stripes over `rect` (excluded content).
    pub fn hatch(&mut self, canvas: &mut Canvas<'_>, rect: Rect, rgba: u32) {
        let color = Color::from_rgba(rgba);
        let step = 8;

        for y in 0..rect.height {
            let mut x = (step - y % step) % step;

            while x < rect.width {
                canvas.hairline(rect.x + x, rect.y + y, 1, false, color);
                x += step;
            }
        }
    }

    /// Straight rectangle edge (hairline separators, rulers).
    pub fn line(&mut self, canvas: &mut Canvas<'_>, rect: Rect, rgba: u32) {
        let color = Color::from_rgba(rgba);

        for row in 0..rect.height {
            canvas.hairline(rect.x, rect.y + row, rect.width.max(0) as u32, false, color);
        }
    }
}

/// Premultiplies `rgba` and blends it over every pixel (full-surface scrims).
pub fn wash(pixels: &mut [u32], rgba: u32) {
    let Color(source) = Color::from_rgba(rgba);
    let inverse = 255 - (source >> 24);

    for pixel in pixels {
        let mut blended = 0;

        for shift in [0, 8, 16, 24] {
            let channel = ((*pixel >> shift) & 255) * inverse / 255 + ((source >> shift) & 255);

            blended |= channel.min(255) << shift;
        }

        *pixel = blended;
    }
}
