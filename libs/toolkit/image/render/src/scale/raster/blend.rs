//! Separable filtering in four `f32` lanes, with the direct kernel where rounding is unsure.

use super::{Axis, OPAQUE, Raster, TapTable, composite};

/// One filtered pixel: blue, green, red and an unused lane that lets the loops vectorize.
pub(in crate::scale) type Sample = [f32; 4];

/// Adding this rounds a small `f32` to the nearest integer, left in its low mantissa bits.
const ROUND: f32 = 12_582_912.;

/// Taps of both axes, with the weights of the lanes and those of the direct kernel.
pub(in crate::scale) struct Taps {
    columns: TapTable,
    offsets: Vec<u32>,
    lanes: Vec<(u32, f32)>,
    /// Source columns the taps read.
    used: std::ops::Range<usize>,
    /// Each column as a box, when every column is one.
    boxes: Option<Vec<Even>>,
}

/// A long reduction: neighbouring pixels that all share one weight, except at both ends.
struct Even {
    /// First and last pixel, relative to `Taps::used`.
    ends: [u32; 2],
    weights: [f32; 2],
    middle: f32,
}

impl Even {
    /// Fewest taps for which one shared weight beats separate products.
    const MIN_TAPS: usize = 6;

    fn new(taps: &[(u32, f32)]) -> Option<Self> {
        let &[(first, first_weight), (_, middle), .., (last, last_weight)] = taps else {
            return None;
        };
        let even = taps[1..taps.len() - 1]
            .iter()
            .zip(first + 1..)
            .all(|(&(x, weight), next)| x == next && weight == middle);

        (taps.len() >= Self::MIN_TAPS && even && last as usize == first as usize + taps.len() - 1)
            .then_some(Self {
                ends: [first, last],
                weights: [first_weight, last_weight],
                middle,
            })
    }

    fn filter(&self, row: &[u32], background: u32) -> Sample {
        let [first, last] = self.ends.map(|x| x as usize);
        let ends =
            [first, last].map(|x| composite(row[x], background).to_le_bytes().map(f32::from));
        let middle = sum(&row[first + 1..last], background).map(|channel| channel as i32 as f32);

        std::array::from_fn(|lane| {
            ends[0][lane] * self.weights[0]
                + middle[lane] * self.middle
                + ends[1][lane] * self.weights[1]
        })
    }
}

/// Exact channel sums of composited pixels; at most 65536 of them, so they fit an `f32` too.
fn sum(pixels: &[u32], background: u32) -> [u32; 4] {
    let mut total = [0; 4];

    // 256 times 255 still fits the 16 bits each packed channel has.
    for pixels in pixels.chunks(256) {
        let mut over = [0; 256];
        let opaque = pixels.iter().fold(OPAQUE, |all, pixel| all & pixel) == OPAQUE;
        let pixels = if opaque {
            pixels
        } else {
            for (over, &pixel) in over.iter_mut().zip(pixels) {
                *over = composite(pixel, background);
            }
            &over[..pixels.len()]
        };
        let (mut outer, mut inner) = (0, 0);

        for pixel in pixels {
            outer += pixel & 0x00ff_00ff;
            inner += pixel >> 8 & 0xff;
        }

        total[0] += outer & 0xffff;
        total[1] += inner;
        total[2] += outer >> 16;
    }

    total
}

impl Taps {
    pub(in crate::scale) fn new(columns: TapTable) -> Self {
        let source = columns.taps.iter().map(|&(x, _)| x);
        let first = source.clone().min().unwrap_or(0);
        let end = source.max().map_or(0, |last| last + 1);

        let lanes: Vec<_> = columns
            .taps
            .iter()
            .map(|&(x, weight)| ((x - first) as u32, weight as f32))
            .collect();
        let boxes = columns
            .offsets
            .windows(2)
            .map(|column| Even::new(&lanes[column[0]..column[1]]))
            .collect();

        Self {
            offsets: columns.offsets.iter().map(|&at| at as u32).collect(),
            lanes,
            used: first..end,
            boxes,
            columns,
        }
    }

    pub(in crate::scale) fn columns(&self) -> &TapTable {
        &self.columns
    }

    /// Samples a part needs: three output rows and one source row.
    pub(in crate::scale) fn scratch(&self, width: usize) -> usize {
        3 * width + self.used.len()
    }
}

/// How far a sum can lie from the direct kernel's.
///
/// Channels are integers up to 255 and the weights of an axis add up to one. Each weight,
/// product and addition is off by at most 2^-24 of its value, so an axis of `n` taps adds
/// less than `255 * (n + 2) * 2^-24`. Doubled for the kernel's own error and the rest.
fn tolerance(x: &Axis, y: &Axis) -> f32 {
    let taps = |axis: &Axis| axis.ratio.max(1.).ceil() as f32 + 1.;

    2. * 255. * (taps(x) + taps(y) + 6.) * (f32::EPSILON / 2.)
}

/// Unpacks composited pixels, one flat loop over bytes so that it vectorizes.
fn unpack(pixels: &[u32], background: u32, samples: &mut [Sample]) {
    for (pixels, samples) in pixels.chunks(64).zip(samples.chunks_mut(64)) {
        let mut bytes = [[0; 4]; 64];

        for (bytes, &pixel) in bytes.iter_mut().zip(pixels) {
            *bytes = composite(pixel, background).to_le_bytes();
        }

        for (sample, byte) in samples
            .as_flattened_mut()
            .iter_mut()
            .zip(bytes.as_flattened())
        {
            *sample = f32::from(*byte);
        }
    }
}

/// `value.round()` for a small nonnegative value, without a library call.
#[inline]
fn round_half_up(value: f64) -> u32 {
    let whole = value as u32;

    whole + u32::from(value - f64::from(whole) >= 0.5)
}

/// The packed pixel, and whether any channel lies within `unsure` of a rounding tie.
#[inline]
fn round(sum: Sample, unsure: f32) -> (u32, bool) {
    let shifted = sum.map(|channel| channel + ROUND);
    let bits = shifted.map(|channel| channel.to_bits() & 255);
    let mut near = false;

    for (channel, shifted) in sum.into_iter().zip(shifted) {
        near |= (channel - (shifted - ROUND)).abs() >= unsure;
    }

    (OPAQUE | bits[2] << 16 | bits[1] << 8 | bits[0], near)
}

impl Raster<'_> {
    /// `exact` with tables: the same products and sums in the same order.
    fn direct(&self, columns: &[(usize, f64)], rows: &[(usize, f64)]) -> u32 {
        let mut rgb = [0.; 3];

        for &(source_y, y_weight) in rows {
            let row = &self.source.pixels[source_y * self.source.width..][..self.source.width];

            for &(source_x, x_weight) in columns {
                let pixel = composite(row[source_x], self.background);

                for (channel, sum) in rgb.iter_mut().enumerate() {
                    *sum += f64::from(pixel >> (channel * 8) & 255) * y_weight * x_weight;
                }
            }
        }

        let [blue, green, red] = rgb.map(round_half_up);
        OPAQUE | red << 16 | green << 8 | blue
    }

    /// Filters one composited source row through the horizontal taps.
    fn filter_row(
        &self,
        source_y: usize,
        taps: &Taps,
        source: &mut [Sample],
        horizontal: &mut [Sample],
    ) {
        let row = &self.source.pixels[source_y * self.source.width..][taps.used.clone()];

        if let Some(boxes) = &taps.boxes {
            for (sample, column) in horizontal.iter_mut().zip(boxes) {
                *sample = column.filter(row, self.background);
            }
            return;
        }

        unpack(row, self.background, source);

        for (sample, column) in horizontal.iter_mut().zip(taps.offsets.windows(2)) {
            let mut sum = [0.; 4];

            for &(x, weight) in &taps.lanes[column[0] as usize..column[1] as usize] {
                let pixel = source[x as usize];
                sum = std::array::from_fn(|lane| sum[lane] + pixel[lane] * weight);
            }

            *sample = sum;
        }
    }

    /// Paints scaled rows starting at output row `first_y`, with [`Taps::scratch`] samples.
    pub(in crate::scale) fn rows_blended(
        &self,
        band: &mut [u32],
        first_y: usize,
        taps: &Taps,
        scratch: &mut [Sample],
    ) {
        let left = (self.stride - self.scaled_width) / 2;
        let unsure = 0.5 - tolerance(&self.x_axis, &self.y_axis);
        let (even, rest) = scratch.split_at_mut(self.scaled_width);
        let (odd, rest) = rest.split_at_mut(self.scaled_width);
        let (sums, source) = rest.split_at_mut(self.scaled_width);
        let mut vertical = Vec::new();
        let mut filtered = super::FilteredRows {
            pixels: [even, odd],
            indices: [None; 2],
        };

        for (index, destination) in band.chunks_exact_mut(self.stride).enumerate() {
            vertical.clear();
            vertical.extend(self.y_axis.taps(first_y + index));

            let mut load = |filtered: &mut super::FilteredRows<'_, Sample>, source_y| {
                filtered.load(source_y, |row| {
                    self.filter_row(source_y, taps, source, row);
                })
            };
            let store = |(x, (sum, pixel)): (usize, (Sample, &mut u32))| {
                let (packed, near) = round(sum, unsure);
                *pixel = if near {
                    self.direct(taps.columns.column(x), &vertical)
                } else {
                    packed
                };
            };
            let destination = &mut destination[left..];

            // Two rows, as in every enlargement: blend and store in one pass.
            if let [(top, top_weight), (bottom, bottom_weight)] = vertical[..] {
                let (top, bottom) = (load(&mut filtered, top), load(&mut filtered, bottom));
                let (top_weight, bottom_weight) = (top_weight as f32, bottom_weight as f32);
                let rows = filtered.pixels[top]
                    .iter()
                    .zip(filtered.pixels[bottom].iter());

                rows.map(|(top, bottom)| {
                    std::array::from_fn(|lane| {
                        top[lane] * top_weight + bottom[lane] * bottom_weight
                    })
                })
                .zip(destination)
                .enumerate()
                .for_each(store);
                continue;
            }

            sums.fill([0.; 4]);
            for &(source_y, weight) in &vertical {
                let slot = load(&mut filtered, source_y);
                let weight = weight as f32;
                let row = filtered.pixels[slot].as_flattened();

                for (sum, channel) in sums.as_flattened_mut().iter_mut().zip(row) {
                    *sum += channel * weight;
                }
            }

            sums.iter()
                .copied()
                .zip(destination)
                .enumerate()
                .for_each(store);
        }
    }
}
