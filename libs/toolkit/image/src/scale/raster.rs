//! Box/tent resampling kernels: separable rows with an exact fallback.

use super::{OPAQUE, composite};
use crate::Image;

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
    /// Tent taps whose weights are exact multiples of 2^-20.
    fn exact_tent(&self) -> bool {
        const GRID: f64 = (1_u32 << 20) as f64;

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
struct FilteredRows<'a> {
    pixels: [&'a mut [[f64; 3]]; 2],
    indices: [Option<usize>; 2],
}

impl FilteredRows<'_> {
    #[inline]
    fn row(&mut self, raster: &Raster<'_>, taps: &TapTable, source_y: usize) -> &[[f64; 3]] {
        let slot = self.load(source_y, |row| raster.filter_row(source_y, taps, row));

        self.pixels[slot]
    }

    #[inline]
    fn load(&mut self, source_y: usize, filter: impl FnOnce(&mut [[f64; 3]])) -> usize {
        let slot = source_y % self.pixels.len();

        if self.indices[slot] != Some(source_y) {
            filter(self.pixels[slot]);
            self.indices[slot] = Some(source_y);
        }

        slot
    }
}

/// Packs BGR channel sums, rounding half up.
#[inline]
fn pack(rgb: [f64; 3]) -> u32 {
    OPAQUE | ((rgb[2] + 0.5) as u32) << 16 | ((rgb[1] + 0.5) as u32) << 8 | (rgb[0] + 0.5) as u32
}

/// Adds `weight` times the BGR channels of `pixel` to `sums`.
#[inline]
fn accumulate(sums: &mut [f64; 3], pixel: u32, weight: f64) {
    for (channel, sum) in sums.iter_mut().enumerate() {
        *sum += f64::from(pixel >> (channel * 8) & 255) * weight;
    }
}

impl Raster<'_> {
    pub(super) fn exact_tents(&self) -> bool {
        self.x_axis.exact_tent() && self.y_axis.exact_tent()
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

    /// Filters one composited source row through the horizontal taps.
    #[inline]
    fn filter_row(&self, source_y: usize, taps: &TapTable, horizontal: &mut [[f64; 3]]) {
        let width = self.source.width;
        let row = &self.source.pixels[source_y * width..][..width];

        for (x, sample) in horizontal.iter_mut().enumerate() {
            let mut rgb = [0.; 3];

            for &(source_x, weight) in taps.column(x) {
                accumulate(&mut rgb, composite(row[source_x], self.background), weight);
            }

            *sample = rgb;
        }
    }

    /// Filter one source row when every column has two taps.
    fn filter_tents(&self, source_y: usize, taps: &TapTable, horizontal: &mut [[f64; 3]]) {
        let src = &self.source.pixels[source_y * self.source.width..][..self.source.width];
        let (pairs, _) = taps.taps.as_chunks::<2>();

        for (sample, pair) in horizontal.iter_mut().zip(pairs) {
            let [(left, left_weight), (right, right_weight)] = *pair;
            let left = composite(src[left], self.background);
            let right = composite(src[right], self.background);

            for (channel, value) in sample.iter_mut().enumerate() {
                let shift = channel * 8;
                *value = f64::from(left >> shift & 255) * left_weight
                    + f64::from(right >> shift & 255) * right_weight;
            }
        }
    }

    /// Fuse the two vertical taps with the output store. With 20 fractional bits
    /// per axis, the 8-bit color products and sums fit in the 53-bit mantissa.
    fn rows_exact_tents(
        &self,
        band: &mut [u32],
        first_y: usize,
        taps: &TapTable,
        filtered: &mut FilteredRows<'_>,
    ) {
        let left = (self.stride - self.scaled_width) / 2;

        for (index, destination) in band.chunks_exact_mut(self.stride).enumerate() {
            let mut vertical = self.y_axis.taps(first_y + index);
            let (top, top_weight) = vertical.next().unwrap();
            let (bottom, bottom_weight) = vertical.next().unwrap();
            let top = filtered.load(top, |row| self.filter_tents(top, taps, row));
            let bottom = filtered.load(bottom, |row| self.filter_tents(bottom, taps, row));

            for (pixel, (top, bottom)) in destination[left..].iter_mut().zip(
                filtered.pixels[top]
                    .iter()
                    .zip(filtered.pixels[bottom].iter()),
            ) {
                *pixel = pack(std::array::from_fn(|channel| {
                    top[channel] * top_weight + bottom[channel] * bottom_weight
                }));
            }
        }
    }

    /// Paints scaled rows starting at output row `first_y` into `band`.
    ///
    /// `scratch` holds two filtered rows and, for the general path, one row of sums.
    pub(super) fn rows(
        &self,
        band: &mut [u32],
        first_y: usize,
        taps: &TapTable,
        scratch: &mut [[f64; 3]],
        exact_tents: bool,
    ) {
        let (even, rest) = scratch.split_at_mut(self.scaled_width);
        let (odd, sums) = rest.split_at_mut(self.scaled_width);
        let mut filtered = FilteredRows {
            pixels: [even, odd],
            indices: [None; 2],
        };

        if exact_tents {
            self.rows_exact_tents(band, first_y, taps, &mut filtered);
            return;
        }

        // A different addition order can affect rounding only near half a unit.
        // Each nonnegative channel sum is bounded by 255; allow for all multiplies and adds.
        let error = 4096.
            * f64::EPSILON
            * (self.x_axis.ratio.ceil() + 2.)
            * (self.y_axis.ratio.ceil() + 2.);

        for (i, destination) in band.chunks_exact_mut(self.stride).enumerate() {
            let y = first_y + i;
            let mut vertical = self.y_axis.taps(y);
            // Both the reduction box and enlargement tent have at least one tap.
            let (source_y, weight) = vertical.next().unwrap();
            let first = filtered.row(self, taps, source_y);

            for (sum, sample) in sums.iter_mut().zip(first) {
                *sum = sample.map(|channel| channel * weight);
            }

            for (source_y, y_weight) in vertical {
                let horizontal = filtered.row(self, taps, source_y);

                for (sum, sample) in sums.iter_mut().zip(horizontal) {
                    for channel in 0..3 {
                        sum[channel] += sample[channel] * y_weight;
                    }
                }
            }

            self.store_row(destination, sums, y, error);
        }
    }

    /// Rounds `sums` into `destination`, recomputing pixels whose rounding
    /// could differ from `exact` by more than `error`.
    #[inline]
    fn store_row(&self, destination: &mut [u32], sums: &[[f64; 3]], y: usize, error: f64) {
        let left = (self.stride - self.scaled_width) / 2;

        for (x, (&rgb, pixel)) in sums.iter().zip(&mut destination[left..]).enumerate() {
            let near_half = rgb
                .into_iter()
                .any(|value| ((value - value as u32 as f64) - 0.5).abs() <= error);
            *pixel = if near_half {
                self.exact(x, y)
            } else {
                pack(rgb)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_tents_match_direct_kernel_at_edges_and_rounding_ties() {
        let source = Image {
            width: 3,
            height: 2,
            pixels: vec![
                0x003572b0, 0x7f13559b, 0xff020406, 0xff010305, 0xff020406, 0xffbacdef,
            ],
        };

        for ratio in [0.5, 0.375, 0.5 + 2_f64.powi(-19)] {
            let raster = Raster {
                source: &source,
                background: 0x112233,
                x_axis: Axis {
                    input: 3,
                    ratio,
                    offset: 0.125,
                },
                y_axis: Axis {
                    input: 2,
                    ratio,
                    offset: -0.5,
                },
                stride: 11,
                scaled_width: 9,
            };

            assert!(raster.exact_tents());

            let mut reference = [0; 11 * 7];
            raster.paint_exact(&mut reference);
            let taps = TapTable::new(&raster.x_axis, raster.scaled_width);
            let mut output = [0; 11 * 7];
            raster.rows(&mut output, 0, &taps, &mut [[0.; 3]; 18], true);

            assert_eq!(output, reference);
        }
    }
}
