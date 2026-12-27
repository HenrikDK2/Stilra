//! SDR shadow of an HDR surface image, painted by the fallback composite.
use super::Image;
use crate::state::PixelStorage;
use stilra_sys_dmabuf::pool::Pool;
use stilra_sys_pixels::color_hdr::{words, words_mut};
use wm_core::layout::Rect;

/// Surface buffers and format the SDR shadow is written into.
pub(super) struct Shadow<'a> {
    pub(super) pixels: &'a mut PixelStorage,
    pub(super) solid_rows: &'a mut [Option<[u8; 4]>],
    /// Pixels per image row.
    pub(super) stride: usize,
    pub(super) ten_bit: bool,
    pub(super) alpha: bool,
    /// Destination SDR reference white in cd/m².
    pub(super) white: f32,
}

/// Convert the native image inside `area` to SDR pixels, splitting rows across
/// `pool` workers when the area is large enough. A converted dma-buf has no
/// native pixels: the renderer draws its shadow (`gpu::dmabuf::shadow`).
pub(super) fn mirror(image: &mut Image, shadow: Shadow<'_>, area: Rect, pool: Option<&Pool>) {
    if area.w == 0 || area.h == 0 || image.gpu {
        return;
    }

    let Shadow {
        pixels,
        solid_rows,
        stride,
        ten_bit,
        alpha,
        white,
    } = shadow;
    let white = super::pixels::sdr_description(white)
        .luminance
        .reference_white;
    let bits = white.to_bits();
    if image
        .fallback
        .as_ref()
        .is_none_or(|(ten, cached, _)| *ten != ten_bit || *cached != bits)
    {
        image.fallback = Some((
            ten_bit,
            bits,
            super::pixels::sdr_rows(&image.source, ten_bit, white),
        ));
    }

    let (_, _, rows) = image.fallback.as_ref().unwrap();
    let first_row = area.y as usize;
    let end_row = (area.y + area.h) as usize;

    // Solid rows convert their one color here; row workers only fill them.
    for y in first_row..end_row {
        let converted = image.raw_rows.get(y).copied().flatten().map(|color| {
            let mut out = [0];
            rows.argb8888(&[u32::from_le_bytes(color)], &mut out, alpha);
            out[0].to_le_bytes()
        });

        if let Some(solid) = solid_rows.get_mut(y) {
            *solid = converted;
        }
    }

    let solid_rows = &*solid_rows;
    let raw = &image.raw[..];
    let row_bytes = stride * 4;
    let x_bytes = area.x as usize * 4;
    let width_bytes = area.w as usize * 4;

    let convert_band = |band_first: usize, band: &mut [u8]| {
        for (dy, row) in band.chunks_exact_mut(row_bytes).enumerate() {
            let y = first_row + band_first + dy;

            // A solid row fills the whole image row, as the shm import does.
            if let Some(color) = solid_rows.get(y).copied().flatten() {
                row.as_chunks_mut::<4>().0.fill(color);
                continue;
            }

            let at = y * row_bytes + x_bytes;
            rows.argb8888(
                words(&raw[at..at + width_bytes]),
                words_mut(&mut row[x_bytes..x_bytes + width_bytes]),
                alpha,
            );
        }
    };

    let band = &mut pixels[first_row * row_bytes..end_row * row_bytes];

    match pool.zip(super::super::parallel::min_rows(area)) {
        Some((pool, min_rows)) => pool.run_rows_mut(band, row_bytes, min_rows, convert_band),
        None => convert_band(0, band),
    }
}
