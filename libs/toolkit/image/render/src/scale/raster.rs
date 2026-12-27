//! Box/tent resampling kernels: separable rows with an exact fallback.

use super::{OPAQUE, composite};
use crate::Image;

mod blend;
pub(super) use blend::{Sample, Taps};

/// Mapping from output pixels to input pixels along one axis.
pub(super) struct Axis {
    /// Input length in pixels.
    pub(super) input: usize,
    /// Input pixels per output pixel.
    pub(super) ratio: f64,
    /// Input position of output pixel 0's left edge.
    pub(super) offset: f64,
}

impl Axis {
    /// Two taps whose weights are exact multiples of 2^-20.
    fn exact_pair(&self) -> bool {
        const GRID: f64 = (1_u32 << 20) as f64;

        // An aligned 2:1 box has two equal weights. A half-pixel crop
        // touches three source pixels and needs the general path.
        if self.ratio == 2. {
            return self.offset.fract() == 0.;
        }

        // The pixel center shift halves the ratio. Offsets already include the crop.
        self.ratio < 1.
            && (self.ratio * (GRID * 0.5)).fract() == 0.
            && (self.offset * GRID).fract() == 0.
    }

    /// Input pixels and weights contributing to output pixel `out`.
    ///
    /// Each tap's weight is its share of a box for reduction, or a linear tent for enlargement.
    fn taps(&self, out: usize) -> impl Iterator<Item = (usize, f64)> {
        let start = out as f64 * self.ratio + self.offset;
        let reducing = self.ratio >= 1.;

        let left = if reducing {
            start
        } else {
            start + (self.ratio - 1.) * 0.5
        };

        let end = if reducing {
            (left + self.ratio).ceil() as i64
        } else {
            left.floor() as i64 + 2
        };

        (left.floor() as i64..end).map(move |i| {
            let weight = if reducing {
                ((left + self.ratio).min(i as f64 + 1.) - left.max(i as f64)) / self.ratio
            } else {
                1. - (left - i as f64).abs()
            };
            (i.clamp(0, self.input as i64 - 1) as usize, weight)
        })
    }
}

/// Horizontal taps of every output column, flattened.
///
/// Column `x` uses `taps[offsets[x]..offsets[x + 1]]`.
pub(super) struct TapTable {
    offsets: Vec<usize>,
    taps: Vec<(usize, f64)>,
}

impl TapTable {
    pub(super) fn new(axis: &Axis, width: usize) -> Self {
        let mut offsets = Vec::with_capacity(width + 1);
        let mut taps = Vec::new();

        for x in 0..width {
            offsets.push(taps.len());
            taps.extend(axis.taps(x));
        }

        offsets.push(taps.len());

        Self { offsets, taps }
    }

    /// Taps of output column `x`.
    #[inline]
    fn column(&self, x: usize) -> &[(usize, f64)] {
        &self.taps[self.offsets[x]..self.offsets[x + 1]]
    }
}

/// Scaling job: source, axis mappings and destination layout.
pub(super) struct Raster<'a> {
    pub(super) source: &'a Image,
    pub(super) background: u32,
    pub(super) x_axis: Axis,
    pub(super) y_axis: Axis,
    /// Destination row length in pixels.
    pub(super) stride: usize,
    /// Scaled image width, centered within each destination row.
    pub(super) scaled_width: usize,
}

/// Keeps adjacent filtered source rows available across vertical taps.
struct FilteredRows<'a, T> {
    pixels: [&'a mut [T]; 2],
    indices: [Option<usize>; 2],
}

impl<T> FilteredRows<'_, T> {
    #[inline]
    fn load(&mut self, source_y: usize, filter: impl FnOnce(&mut [T])) -> usize {
        let slot = source_y % self.pixels.len();

        if self.indices[slot] != Some(source_y) {
            filter(self.pixels[slot]);
            self.indices[slot] = Some(source_y);
        }

        slot
    }
}

/// A weight on the 2^-20 grid as an integer; `Axis::exact_pair` guarantees the grid.
#[inline]
fn grid(weight: f64) -> u32 {
    (weight * f64::from(1_u32 << 20)) as u32
}

impl Raster<'_> {
    pub(super) fn exact_pairs(&self) -> bool {
        self.x_axis.exact_pair() && self.y_axis.exact_pair()
    }

    /// Computes one output pixel directly from the 2D kernel.
    fn exact(&self, x: usize, y: usize) -> u32 {
        let mut rgb = [0.; 3];

        for (source_y, y_weight) in self.y_axis.taps(y) {
            for (source_x, x_weight) in self.x_axis.taps(x) {
                let source_pixel = self.source.pixels[source_y * self.source.width + source_x];
                let pixel = composite(source_pixel, self.background);

                for (channel, sum) in rgb.iter_mut().enumerate() {
                    *sum += f64::from(pixel >> (channel * 8) & 255) * y_weight * x_weight;
                }
            }
        }

        OPAQUE
            | (rgb[2].round() as u32) << 16
            | (rgb[1].round() as u32) << 8
            | rgb[0].round() as u32
    }

    /// Paints every row of `band` with `exact`.
    pub(super) fn paint_exact(&self, band: &mut [u32]) {
        let left = (self.stride - self.scaled_width) / 2;

        for (y, row) in band.chunks_exact_mut(self.stride).enumerate() {
            for (x, pixel) in row[left..][..self.scaled_width].iter_mut().enumerate() {
                *pixel = self.exact(x, y);
            }
        }
    }

    /// Filter one source row when every column has two taps, in units of 2^-20.
    fn filter_pairs(
        &self,
        source_y: usize,
        taps: &[[(usize, u32); 2]],
        horizontal: &mut [[u32; 4]],
    ) {
        let src = &self.source.pixels[source_y * self.source.width..][..self.source.width];

        for (sample, &[(left, left_weight), (right, right_weight)]) in
            horizontal.iter_mut().zip(taps)
        {
            let left = composite(src[left], self.background);
            let right = composite(src[right], self.background);

            for (channel, value) in sample.iter_mut().take(3).enumerate() {
                let shift = channel * 8;
                *value =
                    (left >> shift & 255) * left_weight + (right >> shift & 255) * right_weight;
            }
        }
    }

    pub(super) fn pairs(&self) -> Vec<[(usize, u32); 2]> {
        (0..self.scaled_width)
            .map(|x| {
                let mut taps = self.x_axis.taps(x);
                std::array::from_fn(|_| {
                    let (i, w) = taps.next().expect("exact pair");
                    (i, grid(w))
                })
            })
            .collect()
    }

    /// Fuse the two vertical taps with the output store. Every weight is a multiple
    /// of 2^-20, so integer sums equal the exact products the float kernel rounds.
    pub(super) fn rows_exact_pairs(
        &self,
        band: &mut [u32],
        first_y: usize,
        pairs: &[[(usize, u32); 2]],
    ) {
        const HALF: u64 = 1 << 39;
        let left = (self.stride - self.scaled_width) / 2;
        // Four lanes (the last stays zero) let the channel arithmetic vectorize.
        let mut scratch = vec![[0_u32; 4]; 2 * self.scaled_width];
        let (even, odd) = scratch.split_at_mut(self.scaled_width);
        let mut filtered = FilteredRows {
            pixels: [even, odd],
            indices: [None; 2],
        };

        for (index, destination) in band.chunks_exact_mut(self.stride).enumerate() {
            let mut vertical = self.y_axis.taps(first_y + index);
            let (top, top_weight) = vertical.next().expect("two taps per row");
            let (bottom, bottom_weight) = vertical.next().expect("two taps per row");
            let (top_weight, bottom_weight) =
                (u64::from(grid(top_weight)), u64::from(grid(bottom_weight)));
            let top = filtered.load(top, |row| self.filter_pairs(top, pairs, row));
            let bottom = filtered.load(bottom, |row| self.filter_pairs(bottom, pairs, row));
            let rows = filtered.pixels[top]
                .iter()
                .zip(filtered.pixels[bottom].iter());

            for (pixel, (top, bottom)) in destination[left..].iter_mut().zip(rows) {
                let channel: [u32; 4] = std::array::from_fn(|c| {
                    let sum = u64::from(top[c]) * top_weight + u64::from(bottom[c]) * bottom_weight;
                    ((sum + HALF) >> 40) as u32
                });
                *pixel = OPAQUE | channel[2] << 16 | channel[1] << 8 | channel[0];
            }
        }
    }
}

#[cfg(test)]
mod tests;
