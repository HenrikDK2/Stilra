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

/// 8-bit XRGB8888 to the 10-bit XR30 layout, replicating the top bits.
pub(crate) fn expand_xr30(input: &[u32], output: &mut [u32]) {
    let widen = |v: u32| (v << 2) | (v >> 6);

    for (code, &pixel) in output.iter_mut().zip(input) {
        *code =
            widen((pixel >> 16) & 255) << 20 | widen((pixel >> 8) & 255) << 10 | widen(pixel & 255);
    }
}

/// Blend sprite colors (premultiplied ARGB) over XR30 `pixels`. `encode` turns
/// straight XRGB8888 colors into the output's codes: the same transform frame
/// pixels take, so the sprite looks as it does in SDR mode.
pub(crate) fn blend_xr30_row(
    colors: &[u32],
    pixels: &mut [u32],
    encode: &dyn Fn(&[u32], &mut [u32]),
) {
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

/// Whether the composed SDR frame holds what lies under `sprite` on an HDR output: no
/// surface paints there in output space, so `blend_sdr_row` applies.
pub(crate) fn sdr_under(state: &crate::state::State, sprite: Rect) -> bool {
    use crate::render::hdr_surface::Image;

    !state.surfaces.iter().any(|surface| {
        let shown = surface.buffer_rect().clip(sprite);

        surface.rect.is_some()
            && shown.w > 0
            && shown.h > 0
            && surface
                .hdr
                .as_deref()
                .and_then(Image::output_path)
                .is_some()
    })
}

/// Blend sprite colors (premultiplied ARGB) over `under`, the composed SDR pixels
/// (XRGB8888 bytes) beneath them darkened by `veil`, in SDR signal space as SDR mode
/// does, and write the blend through `encode` into the HDR output `pixels`. Pixels the
/// sprite leaves clear keep their codes.
pub(crate) fn blend_sdr_row(
    colors: &[u32],
    under: &[u8],
    veil: u8,
    pixels: &mut [u32],
    encode: &dyn Fn(&[u32], &mut [u32]),
) {
    let keep = 255 - u32::from(veil);
    let dim = |word: u32| {
        [0, 8, 16].into_iter().fold(0, |out, shift| {
            out | ((((word >> shift) & 255) * keep + 127) / 255) << shift
        })
    };

    for ((colors, under), pixels) in colors
        .chunks(SPAN_PIXELS)
        .zip(under.chunks(SPAN_PIXELS * 4))
        .zip(pixels.chunks_mut(SPAN_PIXELS))
    {
        let mut blended = [0u32; SPAN_PIXELS];
        let mut coded = [0u32; SPAN_PIXELS];

        for ((out, &color), bytes) in blended.iter_mut().zip(colors).zip(under.as_chunks::<4>().0) {
            *out = dim(u32::from_le_bytes(*bytes) & 0x00ff_ffff);
            blend_pixel(out, color);
        }

        encode(&blended[..colors.len()], &mut coded[..colors.len()]);

        for ((pixel, &code), &color) in pixels.iter_mut().zip(&coded).zip(colors) {
            if color >> 24 != 0 {
                *pixel = code;
            }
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
