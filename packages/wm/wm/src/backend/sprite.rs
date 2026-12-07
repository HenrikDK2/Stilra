//! Software cursor sprite geometry and blending, shared by backends that draw the cursor
//! into the output (KMS without a cursor plane, nested).

use crate::cursor_theme::Image;
use wm_core::layout::Rect;

/// Where `image` sits for a pointer at `pointer` (the rectangle's origin).
pub(crate) fn sprite_rect(pointer: Rect, image: &Image) -> Rect {
    Rect::new(
        pointer.x - image.hotspot.0 as i32,
        pointer.y - image.hotspot.1 as i32,
        image.width as i32,
        image.height as i32,
    )
}

/// Blend sprite row `row` (premultiplied ARGB) over `pixels` (XRGB8888), which
/// start at sprite column `column`.
pub(crate) fn blend_row(image: &Image, row: usize, column: usize, pixels: &mut [u32]) {
    let start = row * image.width as usize + column;
    let sprite = &image.pixels[start..start + pixels.len()];

    for (pixel, &over) in pixels.iter_mut().zip(sprite) {
        blend_pixel(pixel, over);
    }
}

/// Maximum pixels per encoded cursor span. Scratch stays on the stack.
pub(crate) const SPAN_PIXELS: usize = 64;

/// Blend a little-endian XRGB span from a source frame or in place.
#[inline]
pub(crate) fn blend_le_span(
    output: &mut [u8],
    under: Option<&[u8]>,
    blend: impl FnOnce(&mut [u32]),
) {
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

pub(crate) fn blend_pixel(pixel: &mut u32, over: u32) {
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
