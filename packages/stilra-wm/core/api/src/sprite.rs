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

/// 8-bit XRGB8888 to the 10-bit XR30 layout, replicating the top bits.
#[inline]
pub fn expand_xr30(input: &[u32], output: &mut [u32]) {
    let widen = |v: u32| (v << 2) | (v >> 6);

    for (code, &pixel) in output.iter_mut().zip(input) {
        *code =
            widen((pixel >> 16) & 255) << 20 | widen((pixel >> 8) & 255) << 10 | widen(pixel & 255);
    }
}

/// Blend sprite colors (premultiplied ARGB) over XR30 `pixels`. `encode` turns
/// straight XRGB8888 colors into the output's codes: the same transform frame
/// pixels take, so the sprite looks as it does in SDR mode.
#[inline]
pub fn blend_xr30_row(colors: &[u32], pixels: &mut [u32], encode: &dyn Fn(&[u32], &mut [u32])) {
    for (colors, pixels) in colors
        .chunks(SPAN_PIXELS)
        .zip(pixels.chunks_mut(SPAN_PIXELS))
    {
        let mut straight = [0u32; SPAN_PIXELS];
        let mut coded = [0u32; SPAN_PIXELS];

        for (out, &color) in straight.iter_mut().zip(colors) {
            *out = unpremultiply(color);
        }

        encode(&straight[..colors.len()], &mut coded[..colors.len()]);

        for ((pixel, &code), &color) in pixels.iter_mut().zip(&coded).zip(colors) {
            blend_code(pixel, code, color >> 24);
        }
    }
}

fn unpremultiply(color: u32) -> u32 {
    let alpha = color >> 24;

    if alpha == 0 {
        return 0;
    }

    [0, 8, 16].into_iter().fold(0, |out, shift| {
        let value = (((color >> shift) & 255) * 255 + alpha / 2) / alpha;
        out | value.min(255) << shift
    })
}

fn blend_code(pixel: &mut u32, code: u32, alpha: u32) {
    if alpha == 0 {
        return;
    }

    if alpha == 255 {
        *pixel = code;
        return;
    }

    *pixel = [0, 10, 20].into_iter().fold(0, |out, shift| {
        let under = (*pixel >> shift) & 1023;
        let over = (code >> shift) & 1023;
        out | ((under * (255 - alpha) + over * alpha + 127) / 255) << shift
    });
}
