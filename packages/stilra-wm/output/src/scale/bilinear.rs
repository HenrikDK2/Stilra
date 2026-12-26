//! Fast bilinear path for untransformed 8-bit buffers: per-column taps are
//! computed once per area. Tiled filtering reuses horizontal weights and
//! any source rows shared between adjacent output rows.

use super::resample::{Area, Source};
use super::surface::Placement;

/// Weight bits; weights run 0..=256.
pub(super) const WEIGHT_BITS: u32 = 8;
pub(super) const WEIGHT_ONE: u32 = 1 << WEIGHT_BITS;
/// Each horizontal filter block holds four unrounded pixels.
const BLOCK_PIXELS: usize = 4;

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
    crop_start: i64,
    crop_len: i64,
    limit: i32,
) -> Vec<Tap> {
    let one = i64::from(WEIGHT_ONE);
    let last = i64::from(limit - 1);
    let divisor = 2 * i64::from(target);
    let span = crop_len;
    let center = (2 * i64::from(range.start) + 1) * span;
    let mut position = crop_start + center / divisor - one / 2;
    let mut remainder = center % divisor;
    let step = 2 * span / divisor;
    let remainder_step = 2 * span % divisor;

    range
        .map(|_| {
            let clamped = position.max(0);
            let first = (clamped >> WEIGHT_BITS).min(last);
            let weight = (clamped & (one - 1)) as u32;

            // Keep the exact quotient for the next pixel center.
            remainder += remainder_step;
            let carry = i64::from(remainder >= divisor);
            remainder -= carry * divisor;
            position += step + carry;

            Tap {
                index: first as usize,
                next: (first + i64::from(weight != 0)).min(last) as usize,
                weight,
            }
        })
        .collect()
}

/// Keeps the fractional bits from the horizontal pass for the vertical pass.
#[inline]
pub(super) fn horizontal_sum(first: [u8; 4], second: [u8; 4], weight: u32) -> [u16; 4] {
    std::array::from_fn(|channel| {
        (u32::from(first[channel]) * (WEIGHT_ONE - weight) + u32::from(second[channel]) * weight)
            as u16
    })
}

/// One rounding after both axes gives the same answer for oriented and untransformed crops.
#[inline]
pub(super) fn vertical_pixel(upper: [u16; 4], lower: [u16; 4], weight: u32) -> [u8; 4] {
    std::array::from_fn(|channel| {
        let sum =
            u32::from(upper[channel]) * (WEIGHT_ONE - weight) + u32::from(lower[channel]) * weight;
        ((sum + WEIGHT_ONE * WEIGHT_ONE / 2) >> (2 * WEIGHT_BITS)) as u8
    })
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
    let [crop_x, crop_y, crop_w, crop_h] = placement.fixed_crop();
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

    // Two output pixels can share a four-pixel source span up to 2:1.
    // Enlargement also benefits from row reuse on the scalar fallback.
    let enlarge = i64::from(target_h) * 256 > crop_h;
    let tiled = if enlarge {
        columns.len() >= 64
    } else {
        columns.len() >= 32 && crop_w <= i64::from(target_w) * 512
    };

    if tiled && rows.len() >= 8 {
        let stride = target_w as usize * 4;
        let offset = rows.start as usize * stride + columns.start as usize * 4;
        let end = offset + (rows.len() - 1) * stride + columns.len() * 4;
        // A wide tile keeps a full scaled window in one pass. Keep setup
        // small for narrow damage and the original tile for enlargement.
        let filter = if !enlarge && columns.len() > 1024 && rows.len() >= 64 {
            filter_rows::<768>
        } else if !enlarge && columns.len() <= 128 {
            filter_rows::<32>
        } else {
            filter_rows::<256>
        };
        filter(
            pixels,
            source_stride,
            &mut target[offset..end],
            stride,
            &column_taps,
            &row_taps,
        );
        return true;
    }

    let texel = |row: usize, column: usize| pixels[row * source_stride + column];

    for (y, row) in rows.zip(row_taps) {
        let start = (y as usize * target_w as usize + columns.start as usize) * 4;
        let end = start + columns.len() * 4;
        let out = target[start..end].as_chunks_mut::<4>().0;

        for (pixel, column) in out.iter_mut().zip(&column_taps) {
            let upper = horizontal_sum(
                texel(row.index, column.index),
                texel(row.index, column.next),
                column.weight,
            );
            let lower = horizontal_sum(
                texel(row.next, column.index),
                texel(row.next, column.next),
                column.weight,
            );
            *pixel = vertical_pixel(upper, lower, row.weight);
        }
    }

    true
}

fn filter_rows<const BLOCKS: usize>(
    source: &[[u8; 4]],
    source_stride: usize,
    target: &mut [u8],
    target_stride: usize,
    columns: &[Tap],
    rows: &[Tap],
) {
    let mut filtered = [[[[0; 4]; BLOCK_PIXELS]; BLOCKS]; 2];

    for (tile, taps) in columns.chunks(BLOCKS * BLOCK_PIXELS).enumerate() {
        let mut cached = [usize::MAX; 2];
        let left = tile * BLOCKS * BLOCK_PIXELS * 4;
        let bytes = taps.len() * 4;

        for (row, out) in rows.iter().zip(target.chunks_mut(target_stride)) {
            for index in [row.index, row.next] {
                // Adjacent source rows use different slots. Clamped taps share one.
                let slot = index % 2;

                if cached[slot] != index {
                    let start = index * source_stride;
                    let input = &source[start..start + source_stride];
                    let output = filtered[slot].as_flattened_mut();
                    for (pixel, tap) in output.iter_mut().zip(taps) {
                        *pixel = horizontal_sum(input[tap.index], input[tap.next], tap.weight);
                    }

                    cached[slot] = index;
                }
            }

            let upper = filtered[row.index % 2].as_flattened();
            let lower = filtered[row.next % 2].as_flattened();
            let out = out[left..left + bytes].as_chunks_mut::<4>().0;
            for (pixel, (&top, &bottom)) in out.iter_mut().zip(upper.iter().zip(lower)) {
                *pixel = vertical_pixel(top, bottom, row.weight);
            }
        }
    }
}
