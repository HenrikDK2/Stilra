//! Fast bilinear path for untransformed 8-bit buffers: per-column taps are
//! computed once per area. Tiled filtering reuses horizontal weights and
//! any source rows shared between adjacent output rows.

use super::resample::{Area, Source};
use super::surface::Placement;
use stilra_sys_pixels::bilinear::{HorizontalFilter, blend_rows};

/// Weight bits; weights run 0..=256.
const WEIGHT_BITS: u32 = 8;
const WEIGHT_ONE: u32 = 1 << WEIGHT_BITS;
/// The even bytes stay in the low word; the odd bytes move to the high word.
const EVEN: u32 = 0x00ff_00ff;
const ODD: u32 = 0xff00_ff00;
/// Each horizontal filter block generates four pixels (16 bytes).
const BLOCK_PIXELS: usize = 4;
const BLOCK_BYTES: usize = BLOCK_PIXELS * 4;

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

/// Half a code in each 16-bit lane.
const ROUND: u64 = 0x0080_0080_0080_0080;

/// Blends two pixel words, rounded: `weight` / 256 of `second` over `first`.
#[inline]
fn mix(first: u32, second: u32, weight: u32) -> u32 {
    let expand = |word| u64::from(word & EVEN) | u64::from(word & ODD) << 24;
    let first = expand(first);
    let second = expand(second);
    // Evaluate first * 256 + 128 + (second - first) * weight modulo 2^64.
    // Each weighted sum fits in its 16-bit lane.
    let weighted = ((first << WEIGHT_BITS) + ROUND)
        .wrapping_add(second.wrapping_sub(first).wrapping_mul(u64::from(weight)));
    let result = weighted >> WEIGHT_BITS;

    (result as u32 & EVEN) | ((result >> 24) as u32 & ODD)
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
        columns.len() >= 32
            && crop_w <= i64::from(target_w) * 512
            && std::is_x86_feature_detected!("avx2")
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

fn filter_rows<const BLOCKS: usize>(
    source: &[[u8; 4]],
    source_stride: usize,
    target: &mut [u8],
    target_stride: usize,
    columns: &[Tap],
    rows: &[Tap],
) {
    let mut filtered = [[[0; BLOCK_BYTES]; BLOCKS]; 2];

    for (tile, taps) in columns.chunks(BLOCKS * BLOCK_PIXELS).enumerate() {
        let mut cached = [usize::MAX; 2];
        let left = tile * BLOCKS * BLOCK_BYTES;
        let bytes = taps.len() * 4;
        let (groups, tail) = taps.as_chunks::<4>();
        let filter = HorizontalFilter::<BLOCKS>::new(
            source_stride,
            groups
                .iter()
                .map(|group| group.map(|tap| (tap.index, tap.next, tap.weight as u8))),
        );

        for (row, out) in rows.iter().zip(target.chunks_mut(target_stride)) {
            for index in [row.index, row.next] {
                // Adjacent source rows use different slots. Clamped taps share one.
                let slot = index % 2;

                if cached[slot] != index {
                    let start = index * source_stride;
                    let input = &source[start..start + source_stride];
                    let output = filtered[slot].as_flattened_mut()[..bytes]
                        .as_chunks_mut::<4>()
                        .0;
                    let (output_groups, output_tail) = output.as_chunks_mut::<4>();

                    if filter
                        .as_ref()
                        .is_some_and(|filter| filter.filter(input, output_groups))
                    {
                        horizontal(input, output_tail, tail);
                    } else {
                        horizontal(input, output, taps);
                    }

                    cached[slot] = index;
                }
            }

            let upper = &filtered[row.index % 2].as_flattened()[..bytes];
            let lower = &filtered[row.next % 2].as_flattened()[..bytes];
            let out = &mut out[left..left + bytes];

            if row.index == row.next {
                out.copy_from_slice(upper);
            } else {
                blend_rows(out, upper, lower, row.weight as u8);
            }
        }
    }
}

fn horizontal(source: &[[u8; 4]], target: &mut [[u8; 4]], taps: &[Tap]) {
    for (pixel, tap) in target.iter_mut().zip(taps) {
        let first = u32::from_ne_bytes(source[tap.index]);
        let next = u32::from_ne_bytes(source[tap.next]);
        *pixel = mix(first, next, tap.weight).to_ne_bytes();
    }
}
