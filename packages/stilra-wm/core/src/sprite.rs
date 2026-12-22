//! The pointer image as pixels: where it sits and how it blends into XRGB8888 rows.

use crate::layout::Rect;

/// A cursor image: premultiplied ARGB8888 pixels, row-major, `width * height` long.
#[derive(Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Pointer position inside the image.
    pub hotspot: (u32, u32),
    pub pixels: Vec<u32>,
}

impl Image {
    /// The built-in arrow: black outline, white fill, tip (hotspot) at the top-left pixel.
    pub fn arrow() -> Self {
        let (width, height) = (10, 20);
        let mut pixels = vec![0; (width * height) as usize];

        for y in 0..height {
            let last = y / 2;

            for x in 0..=last {
                let edge = x == 0 || x == last;
                pixels[(y * width + x) as usize] = if edge { 0xff00_0000 } else { u32::MAX };
            }
        }

        Self {
            width,
            height,
            hotspot: (0, 0),
            pixels,
        }
    }

    /// Nearest-neighbour copy scaled by `units_120` / 120, hotspot included.
    pub fn scaled(&self, units_120: u32) -> Self {
        let scale = |value: u32| ((u64::from(value) * u64::from(units_120) + 60) / 120) as u32;
        let width = scale(self.width).max(1);
        let height = scale(self.height).max(1);
        let mut pixels = Vec::with_capacity((width * height) as usize);

        for y in 0..height {
            let source_y = (u64::from(y) * u64::from(self.height) / u64::from(height)) as u32;

            for x in 0..width {
                let source_x = (u64::from(x) * u64::from(self.width) / u64::from(width)) as u32;
                pixels.push(self.pixels[(source_y * self.width + source_x) as usize]);
            }
        }

        Self {
            width,
            height,
            hotspot: (scale(self.hotspot.0), scale(self.hotspot.1)),
            pixels,
        }
    }
}

/// Where `image` sits for a pointer at `pointer` (the rectangle's origin).
#[inline]
pub fn sprite_rect(pointer: Rect, image: &Image) -> Rect {
    Rect::new(
        pointer.x - image.hotspot.0 as i32,
        pointer.y - image.hotspot.1 as i32,
        image.width as i32,
        image.height as i32,
    )
}

/// Blend sprite row `row` (premultiplied ARGB) over `pixels` (XRGB8888), which
/// start at sprite column `column`.
#[inline]
pub fn blend_row(image: &Image, row: usize, column: usize, pixels: &mut [u32]) {
    let start = row * image.width as usize + column;
    let sprite = &image.pixels[start..start + pixels.len()];

    for (pixel, &over) in pixels.iter_mut().zip(sprite) {
        blend_pixel(pixel, over);
    }
}

/// Maximum pixels per encoded cursor span. Scratch stays on the stack.
pub const SPAN_PIXELS: usize = 64;

/// Blend a little-endian XRGB span from a source frame or in place.
#[inline]
pub fn blend_le_span(output: &mut [u8], under: Option<&[u8]>, blend: impl FnOnce(&mut [u32])) {
    let mut scratch = [0u32; SPAN_PIXELS];
    let pixels = &mut scratch[..output.len() / 4];

    for (pixel, bytes) in pixels
        .iter_mut()
        .zip(under.unwrap_or(output).as_chunks::<4>().0)
    {
        *pixel = u32::from_le_bytes(*bytes);
    }

    blend(pixels);

    for (bytes, pixel) in output.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
        *bytes = pixel.to_le_bytes();
    }
}

/// Blend one premultiplied ARGB pixel over an XRGB8888 pixel.
#[inline]
pub fn blend_pixel(pixel: &mut u32, over: u32) {
    let alpha = over >> 24;

    if alpha == 0xff {
        *pixel = over;
        return;
    }

    if alpha == 0 {
        return;
    }

    let keep = 255 - alpha;
    let mut out = 0;

    for shift in [0, 8, 16] {
        let under = (*pixel >> shift) & 0xff;
        let top = (over >> shift) & 0xff;
        let value = (top + (under * keep + 127) / 255).min(255);
        out |= value << shift;
    }

    *pixel = out;
}
