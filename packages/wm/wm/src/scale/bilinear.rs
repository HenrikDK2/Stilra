//! Fast bilinear path for untransformed 8-bit buffers: per-column taps are
//! computed once per area, rows are read as packed words and two channels
//! blend per multiply.

use super::resample::{Area, Source};
use super::surface::Placement;

/// Weight bits; weights run 0..=256.
const WEIGHT_BITS: u32 = 8;
const WEIGHT_ONE: u32 = 1 << WEIGHT_BITS;
/// Even bytes of a pixel word (blue, red); odd bytes shift down onto them.
const LANES: u32 = 0x00ff_00ff;

/// One destination column or row: the first source index and the weight of
/// the next one.
#[derive(Clone, Copy)]
struct Tap {
    index: usize,
    next: usize,
    weight: u32,
}

/// Taps for destination indices `range` when `target` pixels show `crop_len`
/// source pixels from `crop_start`; `limit` is the source length.
fn taps(
    range: std::ops::Range<i32>,
    target: i32,
    crop_start: i32,
    crop_len: i32,
    limit: i32,
) -> Vec<Tap> {
    let one = i64::from(WEIGHT_ONE);
    let last = i64::from(limit - 1);

    range
        .map(|index| {
            // Source position of the destination pixel center, in 1/256 px.
            let center =
                (2 * i64::from(index) + 1) * i64::from(crop_len) * one / (2 * i64::from(target));
            let position = (i64::from(crop_start) * one + center - one / 2).max(0);
            let first = (position >> WEIGHT_BITS).min(last);

            Tap {
                index: first as usize,
                next: (first + 1).min(last) as usize,
                weight: (position & (one - 1)) as u32,
            }
        })
        .collect()
}

/// Blends two pixel words: `weight` / 256 of `second` over `first`.
#[inline]
fn mix(first: u32, second: u32, weight: u32) -> u32 {
    let keep = WEIGHT_ONE - weight;
    let even = ((first & LANES) * keep + (second & LANES) * weight) >> WEIGHT_BITS;
    let odd = ((first >> 8 & LANES) * keep + (second >> 8 & LANES) * weight) >> WEIGHT_BITS;

    (even & LANES) | (odd & LANES) << 8
}

/// Writes `area` of the physical image; `false` when this path does not apply.
pub(super) fn normal(
    source: &Source<'_>,
    placement: &Placement,
    target: &mut [u8],
    area: Area,
) -> bool {
    if source.ten_bit || !placement.transform.is_normal() {
        return false;
    }

    let (target_w, target_h) = placement.physical;
    let (crop_x, crop_y, crop_w, crop_h) = placement.crop;
    let (x0, y0, w, h) = area;
    let columns = x0.max(0)..(x0 + w).min(target_w);
    let rows = y0.max(0)..(y0 + h).min(target_h);

    if columns.is_empty() || rows.is_empty() {
        return true;
    }

    let source_stride = source.width as usize;
    let pixels = source.pixels.as_chunks::<4>().0;
    let column_taps = taps(columns.clone(), target_w, crop_x, crop_w, source.width);
    let row_taps = taps(rows.clone(), target_h, crop_y, crop_h, source.height);
    let word = |row: usize, column: usize| u32::from_ne_bytes(pixels[row * source_stride + column]);

    for (y, row) in rows.zip(row_taps) {
        let start = (y as usize * target_w as usize + columns.start as usize) * 4;
        let end = start + columns.len() * 4;
        let out = target[start..end].as_chunks_mut::<4>().0;

        for (pixel, column) in out.iter_mut().zip(&column_taps) {
            let upper = mix(
                word(row.index, column.index),
                word(row.index, column.next),
                column.weight,
            );
            let lower = mix(
                word(row.next, column.index),
                word(row.next, column.next),
                column.weight,
            );
            *pixel = mix(upper, lower, row.weight).to_ne_bytes();
        }
    }

    true
}
