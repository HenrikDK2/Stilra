//! Inverse DCT and conversion of component samples to oriented ARGB pixels.

use super::{Component, Decoder};
use crate::{Error, Image};

/// EXIF orientation of an image stored upright.
const ORIENTATION_UPRIGHT: u8 = 1;

/// EXIF orientations from this value up swap rows and columns.
const FIRST_TRANSPOSED_ORIENTATION: u8 = 5;

/// Upright images with at least this many pixels pack rows on several threads.
const PARALLEL_PIXEL_THRESHOLD: usize = 4 * 1024 * 1024;

/// Most threads used to pack rows.
const MAX_ROW_WORKERS: usize = 4;

const OPAQUE_ALPHA: u8 = 255;

/// Chroma samples are stored offset by half the sample range.
const CHROMA_OFFSET: i32 = 128;

// YCbCr to RGB coefficients (JFIF, full range) in 16.16 fixed point.
const CR_TO_RED: i32 = 91881;
const CB_TO_GREEN: i32 = 22554;
const CR_TO_GREEN: i32 = 46802;
const CB_TO_BLUE: i32 = 116130;

/// Rounding term added before dropping the 16 fraction bits.
const FIXED_POINT_HALF: i32 = 32768;

impl Decoder {
    /// Converts all decoded components into the final, oriented image.
    pub(super) fn finish(mut self) -> Result<Image, Error> {
        self.finish_components()?;

        let divisor = 8 / self.scale.side();
        self.width = self.width.div_ceil(divisor);
        self.height = self.height.div_ceil(divisor);
        let (width, height) = (self.width, self.height);
        let mut pixels = vec![0; width * height];
        let transposed = self.orientation >= FIRST_TRANSPOSED_ORIENTATION;
        let output_width = if transposed { height } else { width };

        let workers = self.row_workers(pixels.len());

        if workers == 1 {
            self.pack_rows(&mut pixels, 0, height, output_width);
        } else {
            self.pack_rows_parallel(&mut pixels, workers, output_width)?;
        }

        Ok(Image {
            width: output_width,
            height: if transposed { width } else { height },
            pixels,
        })
    }

    /// Checks every component received data and converts the coefficients
    /// of progressive frames to samples.
    fn finish_components(&mut self) -> Result<(), Error> {
        if self.components.is_empty() {
            return Err("missing JPEG frame");
        }

        for component in &mut self.components {
            let quant = &self.quant[component.quant_table];

            if component.lowest_bit[0] < 0 || quant.contains(&0) {
                return Err("missing JPEG component data");
            }

            let stride = self.scale.side().pow(2);

            if !component.blocks.is_empty() {
                component.samples.resize(component.blocks.len() * stride, 0);
            }

            for (block, output) in component
                .blocks
                .iter()
                .zip(component.samples.chunks_exact_mut(stride))
            {
                self.scale.block(block, quant, &self.matrix, output);
            }

            component.blocks = Vec::new();
        }

        Ok(())
    }

    /// Threads used to pack rows; rotated or mirrored output is packed on one thread.
    fn row_workers(&self, pixel_count: usize) -> usize {
        if self.worker_limit > 1
            && self.orientation == ORIENTATION_UPRIGHT
            && pixel_count >= PARALLEL_PIXEL_THRESHOLD
        {
            std::thread::available_parallelism()
                .map_or(1, |n| n.get().min(MAX_ROW_WORKERS).min(self.worker_limit))
        } else {
            1
        }
    }

    /// Packs equal bands of rows on `workers` threads; the calling thread packs the first band.
    fn pack_rows_parallel(
        &self,
        pixels: &mut [u32],
        workers: usize,
        output_width: usize,
    ) -> Result<(), Error> {
        let (width, height) = (self.width, self.height);
        let band = height.div_ceil(workers);

        std::thread::scope(|scope| {
            let (first, rest) = pixels.split_at_mut((width * band).min(width * height));

            for (i, band_pixels) in rest.chunks_mut(width * band).enumerate() {
                let start = (i + 1) * band;
                let end = (start + band).min(height);
                crate::spawn_worker(
                    scope,
                    Box::new(move || self.pack_rows(band_pixels, start, end, output_width)),
                )
                .map_err(|_| "cannot start JPEG row worker")?;
            }

            self.pack_rows(first, 0, band, output_width);
            Ok(())
        })
    }

    /// Converts image rows `start..end` into ARGB pixels, placed according to the orientation.
    /// `pixels` starts at row `start` when upright and holds the whole image otherwise.
    fn pack_rows(&self, pixels: &mut [u32], start: usize, end: usize, output_width: usize) {
        let width = self.width;
        let upright = self.orientation == ORIENTATION_UPRIGHT;
        let mut rows: Vec<_> = self.components.iter().map(|_| vec![0u8; width]).collect();
        let mut scratch = vec![0; if upright { 0 } else { width }];

        for y in start..end {
            self.expand_rows(&mut rows, y, y == start);

            let out = if upright {
                &mut pixels[(y - start) * width..(y - start + 1) * width]
            } else {
                scratch.as_mut_slice()
            };
            self.convert_row(&rows, out);

            for (x, &pixel) in scratch.iter().enumerate() {
                pixels[self.oriented_index(x, y, output_width)] = pixel;
            }
        }
    }

    /// Upsamples each component's samples for image row `y` into `rows`,
    /// skipping components whose sample row did not change.
    #[inline]
    fn expand_rows(&self, rows: &mut [Vec<u8>], y: usize, first_row: bool) {
        for (component, row) in self.components.iter().zip(rows) {
            let sample_row = y * component.vertical / self.max_vertical;

            if first_row || sample_row != (y - 1) * component.vertical / self.max_vertical {
                component.expand_row(row, self.max_horizontal, sample_row, self.scale.side());
            }
        }
    }

    /// Converts one row of full-resolution component samples to ARGB.
    #[inline]
    fn convert_row(&self, rows: &[Vec<u8>], out: &mut [u32]) {
        match rows {
            [luma] => {
                for (dst, &gray) in out.iter_mut().zip(luma) {
                    *dst = u32::from_be_bytes([OPAQUE_ALPHA, gray, gray, gray]);
                }
            }
            [reds, greens, blues] if self.rgb => {
                for (((dst, &red), &green), &blue) in
                    out.iter_mut().zip(reds).zip(greens).zip(blues)
                {
                    *dst = u32::from_be_bytes([OPAQUE_ALPHA, red, green, blue]);
                }
            }
            [lumas, blue_chromas, red_chromas] => {
                let samples = lumas.iter().zip(blue_chromas).zip(red_chromas);

                for (dst, ((&luma, &cb), &cr)) in out.iter_mut().zip(samples) {
                    *dst = ycbcr_to_argb(luma, cb, cr);
                }
            }
            _ => unreachable!("JPEG frame validates component count"),
        }
    }

    /// Index in the output image of source pixel (`x`, `y`) after applying the EXIF orientation.
    #[inline]
    fn oriented_index(&self, x: usize, y: usize, output_width: usize) -> usize {
        let (width, height) = (self.width, self.height);

        let (column, row) = match self.orientation {
            // Mirrored horizontally.
            2 => (width - 1 - x, y),
            // Rotated 180 degrees.
            3 => (width - 1 - x, height - 1 - y),
            // Mirrored vertically.
            4 => (x, height - 1 - y),
            // Transposed.
            5 => (y, x),
            // Rotated 90 degrees clockwise.
            6 => (height - 1 - y, x),
            // Transversed.
            7 => (height - 1 - y, width - 1 - x),
            // Rotated 90 degrees counterclockwise.
            8 => (y, width - 1 - x),
            _ => (x, y),
        };

        row * output_width + column
    }
}

#[inline]
fn ycbcr_to_argb(luma: u8, cb: u8, cr: u8) -> u32 {
    let luma = i32::from(luma);
    let cb = i32::from(cb) - CHROMA_OFFSET;
    let cr = i32::from(cr) - CHROMA_OFFSET;

    let red = luma + ((CR_TO_RED * cr + FIXED_POINT_HALF) >> 16);
    let green = luma - ((CB_TO_GREEN * cb + CR_TO_GREEN * cr + FIXED_POINT_HALF) >> 16);
    let blue = luma + ((CB_TO_BLUE * cb + FIXED_POINT_HALF) >> 16);

    u32::from_be_bytes([
        OPAQUE_ALPHA,
        red.clamp(0, 255) as u8,
        green.clamp(0, 255) as u8,
        blue.clamp(0, 255) as u8,
    ])
}

/// DCT basis: `matrix[x][u]` is the weight of frequency `u` at sample position `x`,
/// including the 1/2 and 1/sqrt(2) normalization of the 8-point IDCT.
pub(super) fn matrix(side: usize) -> [[f64; 8]; 8] {
    std::array::from_fn(|x| {
        std::array::from_fn(|u| {
            let norm = if u == 0 {
                std::f64::consts::FRAC_1_SQRT_2
            } else {
                1.
            };
            0.5 * norm
                * ((2 * x + 1) as f64 * u as f64 * std::f64::consts::PI / (2 * side) as f64).cos()
        })
    })
}

/// Level-shifts an IDCT output by 128 and rounds it half up to a clamped sample.
pub(super) fn sample(value: f64) -> u8 {
    let shifted = (128. + value).clamp(0., 255.);
    let whole = shifted as u8;

    whole + u8::from(shifted - f64::from(whole) >= 0.5)
}

/// Dequantizes a block of natural-order coefficients and transforms it to samples.
///
/// Rows and the whole block skip the full transform when their AC terms are zero.
pub(super) fn idct(block: &[i32; 64], quant: &[u16; 64], matrix: &[[f64; 8]; 8]) -> [u8; 64] {
    if block[1..].iter().all(|&v| v == 0) {
        let dc = matrix[0][0] * f64::from(block[0]) * f64::from(quant[0]);
        return [sample(matrix[0][0] * dc); 64];
    }

    let mut out = [0; 64];
    let mut temp = [[0.; 8]; 8];
    let mut constant_rows = true;

    for (v, row) in temp.iter_mut().enumerate() {
        if block[v * 8 + 1..v * 8 + 8].iter().all(|&n| n == 0) {
            row.fill(matrix[0][0] * f64::from(block[v * 8]) * f64::from(quant[v * 8]));
            continue;
        }

        constant_rows = false;

        for (x, basis) in matrix.iter().enumerate() {
            row[x] = basis
                .iter()
                .enumerate()
                .map(|(u, &f)| f * f64::from(block[v * 8 + u]) * f64::from(quant[v * 8 + u]))
                .sum();
        }
    }

    for (y, basis) in matrix.iter().enumerate() {
        if constant_rows {
            let value: f64 = basis.iter().enumerate().map(|(v, f)| f * temp[v][0]).sum();
            out[y * 8..y * 8 + 8].fill(sample(value));
            continue;
        }

        for x in 0..8 {
            let value: f64 = basis.iter().enumerate().map(|(v, f)| f * temp[v][x]).sum();
            out[y * 8 + x] = sample(value);
        }
    }

    out
}

impl Component {
    /// Copies sample row `sample_row` of this component into `out`, replicating samples
    /// horizontally when the component is subsampled relative to `max_horizontal`.
    fn expand_row(&self, out: &mut [u8], max_horizontal: usize, sample_row: usize, side: usize) {
        let stride = side * side;
        let first_block = sample_row / side * self.stride * stride;
        let blocks = &self.samples[first_block..][..self.stride * stride];
        let row_offset = sample_row % side * side;

        if self.horizontal == max_horizontal {
            for (chunk, block) in out.chunks_mut(side).zip(blocks.chunks_exact(stride)) {
                chunk.copy_from_slice(&block[row_offset..row_offset + chunk.len()]);
            }
        } else if self.horizontal * 2 == max_horizontal {
            for (chunk, block) in out.chunks_mut(side * 2).zip(blocks.chunks_exact(stride)) {
                for (pair, &sample) in chunk
                    .chunks_mut(2)
                    .zip(&block[row_offset..row_offset + side])
                {
                    pair.fill(sample);
                }
            }
        } else {
            for (x, dst) in out.iter_mut().enumerate() {
                let source_column = x * self.horizontal / max_horizontal;
                *dst = blocks[source_column / side * stride + row_offset + source_column % side];
            }
        }
    }
}
