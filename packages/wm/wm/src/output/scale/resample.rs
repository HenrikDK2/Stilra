//! Bilinear resampling of a client buffer into the physical size it covers,
//! applying the viewport crop and the buffer transform on the way.

use super::surface::{Placement, Transform};

/// Source pixels: a `width` by `height` buffer with 4 bytes per pixel.
pub struct Source<'a> {
    pub pixels: &'a [u8],
    pub width: i32,
    pub height: i32,
    /// Packed 10-bit pixels cannot be blended per byte; they sample nearest.
    pub ten_bit: bool,
}

impl Source<'_> {
    /// Sample one physical pixel without allocating a destination image.
    pub(crate) fn sample(&self, placement: &Placement, (x, y): (i32, i32)) -> [u8; 4] {
        let (crop_x, crop_y, crop_w, crop_h) = placement.crop;
        let across = position(x, placement.physical.0, crop_x, crop_w);
        let down = position(y, placement.physical.1, crop_y, crop_h);
        let oriented = Oriented::new(self, placement.transform);

        if self.ten_bit {
            oriented.nearest(across, down)
        } else {
            oriented.bilinear(across, down)
        }
    }
}

/// Destination area `(x, y, w, h)` inside the physical image.
pub type Area = (i32, i32, i32, i32);

/// Fixed-point fraction bits of the sampling position.
const FRACTION_BITS: u32 = 8;
const ONE: i64 = 1 << FRACTION_BITS;

/// Writes `area` of the `placement.physical`-sized image `target` from `source`.
pub fn resample(source: &Source<'_>, placement: &Placement, target: &mut [u8], area: Area) {
    let (target_w, target_h) = placement.physical;
    let (crop_x, crop_y, crop_w, crop_h) = placement.crop;
    let needed = target_w as usize * target_h as usize * 4;

    if target.len() < needed || crop_w <= 0 || crop_h <= 0 || target_w <= 0 || target_h <= 0 {
        return;
    }

    if placement.transform.is_normal()
        && (crop_w, crop_h) == (target_w, target_h)
        && crop_x >= 0
        && crop_y >= 0
        && i64::from(crop_x) + i64::from(crop_w) <= i64::from(source.width)
        && i64::from(crop_y) + i64::from(crop_h) <= i64::from(source.height)
    {
        copy_crop(source, placement, target, area);
        return;
    }

    if super::bilinear::normal(source, placement, target, area) {
        return;
    }

    let oriented = Oriented::new(source, placement.transform);
    let (x0, y0, w, h) = area;

    for y in y0.max(0)..(y0 + h).min(target_h) {
        let down = position(y, target_h, crop_y, crop_h);
        let row_start = y as usize * target_w as usize * 4;

        for x in x0.max(0)..(x0 + w).min(target_w) {
            let across = position(x, target_w, crop_x, crop_w);

            let pixel = if source.ten_bit {
                oriented.nearest(across, down)
            } else {
                oriented.bilinear(across, down)
            };

            let start = row_start + x as usize * 4;
            target[start..start + 4].copy_from_slice(&pixel);
        }
    }
}

fn copy_crop(source: &Source<'_>, placement: &Placement, target: &mut [u8], area: Area) {
    let (target_w, target_h) = placement.physical;
    let (crop_x, crop_y, _, _) = placement.crop;
    let (x, y, width, height) = area;
    let left = x.max(0);
    let right = (x + width).min(target_w);

    if left >= right {
        return;
    }

    // At 1:1, every destination pixel center lands on a source pixel center.
    let bytes = (right - left) as usize * 4;
    let source_stride = source.width as usize * 4;
    let target_stride = target_w as usize * 4;
    let source_column = (crop_x + left) as usize * 4;
    let target_column = left as usize * 4;

    for row in y.max(0)..(y + height).min(target_h) {
        let from = (crop_y + row) as usize * source_stride + source_column;
        let to = row as usize * target_stride + target_column;
        target[to..to + bytes].copy_from_slice(&source.pixels[from..from + bytes]);
    }
}

/// Fixed-point source position of destination pixel `index`'s center.
fn position(index: i32, target: i32, crop_start: i32, crop_len: i32) -> i64 {
    let center = (2 * i64::from(index) + 1) * i64::from(crop_len) * ONE / (2 * i64::from(target));

    i64::from(crop_start) * ONE + center - ONE / 2
}

/// The source seen through the inverse buffer transform: coordinates are in
/// surface orientation, reads go to the matching buffer pixel.
struct Oriented<'a> {
    source: &'a Source<'a>,
    transform: Transform,
    /// Oriented size: buffer size with axes swapped for 90/270 transforms.
    width: i32,
    height: i32,
}

impl<'a> Oriented<'a> {
    fn new(source: &'a Source<'a>, transform: Transform) -> Self {
        let (width, height) = if transform.swaps_axes() {
            (source.height, source.width)
        } else {
            (source.width, source.height)
        };

        Self {
            source,
            transform,
            width,
            height,
        }
    }

    /// Buffer pixel at oriented pixel `(x, y)`, clamped to the edges.
    fn pixel(&self, x: i64, y: i64) -> [u8; 4] {
        let x = x.clamp(0, i64::from(self.width) - 1) as i32;
        let y = y.clamp(0, i64::from(self.height) - 1) as i32;
        let right = self.width - 1;
        let bottom = self.height - 1;

        let (buffer_x, buffer_y) = match self.transform.0 {
            1 => (bottom - y, x),
            2 => (right - x, bottom - y),
            3 => (y, right - x),
            4 => (right - x, y),
            5 => (bottom - y, right - x),
            6 => (x, bottom - y),
            7 => (y, x),
            _ => (x, y),
        };

        let start = (buffer_y as usize * self.source.width as usize + buffer_x as usize) * 4;
        let mut pixel = [0; 4];
        pixel.copy_from_slice(&self.source.pixels[start..start + 4]);

        pixel
    }

    /// Pixel nearest the fixed-point position `(across, down)`.
    fn nearest(&self, across: i64, down: i64) -> [u8; 4] {
        self.pixel(
            (across + ONE / 2) >> FRACTION_BITS,
            (down + ONE / 2) >> FRACTION_BITS,
        )
    }

    /// Weighted average of the four nearest pixels; premultiplied input keeps
    /// the blend correct at transparent edges.
    fn bilinear(&self, across: i64, down: i64) -> [u8; 4] {
        let left = across >> FRACTION_BITS;
        let top = down >> FRACTION_BITS;
        let fx = across & (ONE - 1);
        let fy = down & (ONE - 1);

        let top_left = self.pixel(left, top);
        let top_right = self.pixel(left + 1, top);
        let bottom_left = self.pixel(left, top + 1);
        let bottom_right = self.pixel(left + 1, top + 1);

        let mut out = [0; 4];

        for channel in 0..4 {
            let upper =
                i64::from(top_left[channel]) * (ONE - fx) + i64::from(top_right[channel]) * fx;
            let lower = i64::from(bottom_left[channel]) * (ONE - fx)
                + i64::from(bottom_right[channel]) * fx;
            let value = upper * (ONE - fy) + lower * fy;
            let rounded = (value + ONE * ONE / 2) >> (2 * FRACTION_BITS);
            out[channel] = rounded.clamp(0, 255) as u8;
        }

        out
    }
}
