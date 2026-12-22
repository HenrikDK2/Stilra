//! The software cursor on KMS outputs without a cursor plane: `wm_core::sprite` in the
//! output's 10-bit codes.

use wm_core::layout::Rect;
use wm_core::sprite::SPAN_PIXELS;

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
                .image
                .hdr
                .as_deref()
                .and_then(Image::output_path)
                .is_some()
    })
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
