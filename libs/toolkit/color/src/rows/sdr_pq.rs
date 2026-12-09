//! Opaque 8-bit SDR to PQ10: per-channel contributions summed in light, then one
//! interpolated code lookup and a static blue-noise dither (see `dither`).
use super::dither::{self, Depth, Window};
use super::{channels, pack};
use crate::spans::convert_spans_at;
use crate::{Rgb, Transfer, Transform};

// Light bins keep seven mantissa bits per exponent, from 2^-32 nits upward.
const CODE_SHIFT: u32 = 16;
const CODE_BASE: u32 = (127 - 32) << 7;

/// Mantissa bits below a bin edge, as a float scale.
const BIN_SCALE: f32 = 1. / (1 << CODE_SHIFT) as f32;

/// Largest 8-bit code, as a float scale.
const MAX_CODE_8: f32 = 255.;

/// Largest 10-bit code, as a float scale.
const MAX_CODE_10: f32 = 1023.;

/// Largest allowed excess of a matrix row sum over one.
const WHITE_TOLERANCE: f32 = 1e-6;

/// Specialized rows for SDR content on a PQ output; see `Transform::sdr_pq_rows`.
pub struct SdrPqRows {
    /// Destination light from each source channel code: `[channel][code][output channel]`.
    contributions: [[Rgb; 256]; 3],
    /// 8-bit signal code to light in cd/m².
    decode: [f32; 256],
    matrix: [Rgb; 3],
    /// Unrounded PQ10 code (0..=1023) at the lower edge of each light bin; indexed by
    /// float bits above `CODE_BASE`, interpolated across the bin, with one spare entry.
    codes: Vec<f32>,
    depth: Depth,
    kernel: Option<SdrKernel>,
}

/// Decode table, matrix and interpolated code table (two or more entries) of a transform.
pub type SdrTables<'a> = (&'a [f32; 256], &'a [Rgb; 3], &'a [f32]);

/// Returns the length of the converted prefix. Arguments: source and destination words,
/// the tables, the 32 dither thresholds starting at the first pixel, and whether to
/// dither at the eight-bit step.
pub type SdrKernel = fn(&[u32], &mut [u32], SdrTables<'_>, &Window, bool) -> usize;

impl Transform {
    /// Available for opaque SDR with a nonnegative, white-preserving conversion
    /// fitting a PQ destination. Generic tone/gamut operations are then redundant.
    pub fn sdr_pq_rows(&self) -> Option<SdrPqRows> {
        if !matches!(self.src.kind, Transfer::Srgb | Transfer::Gamma22)
            || self.dst.kind != Transfer::Pq
            || self.tone.is_some()
            || self.src.white > self.dst.peak
            || !self.matrix.iter().all(is_white_preserving_row)
        {
            return None;
        }

        let decode = std::array::from_fn(|code| self.src.decode(code as f32 / MAX_CODE_8));
        let contributions = std::array::from_fn(|channel| {
            decode.map(|light| self.matrix.map(|row| row[channel] * light))
        });

        Some(SdrPqRows {
            contributions,
            decode,
            matrix: self.matrix,
            kernel: None,
            depth: Depth::Ten,
            codes: self.pq_code_table(),
        })
    }

    /// Unrounded PQ10 code at each light bin's lower edge, up to reference white.
    fn pq_code_table(&self) -> Vec<f32> {
        let last = (self.src.white.to_bits() >> CODE_SHIFT).max(CODE_BASE) + 3;

        (CODE_BASE..=last)
            .map(|bin| {
                let edge = f32::from_bits(bin << CODE_SHIFT);

                // Black stays exactly black; the first bin sits at 2^-32 nits.
                if bin == CODE_BASE {
                    0.
                } else {
                    (self.dst.encode(edge) * MAX_CODE_10).clamp(0., MAX_CODE_10)
                }
            })
            .collect()
    }
}

/// Nonnegative row summing to at most one, so white never exceeds reference white.
fn is_white_preserving_row(row: &Rgb) -> bool {
    row.iter().all(|weight| *weight >= 0.) && row.iter().sum::<f32>() < 1. + WHITE_TOLERANCE
}

/// Unrounded PQ10 code of `light`, interpolated inside its bin; `codes` has two or more entries.
fn interpolate(codes: &[f32], light: f32) -> f32 {
    let bits = light.to_bits();
    let Some(bin) = (bits >> CODE_SHIFT).checked_sub(CODE_BASE) else {
        return 0.;
    };

    let bin = (bin as usize).min(codes.len() - 2);
    let low = codes[bin];
    let high = codes[bin + 1];
    let fraction = (bits & ((1 << CODE_SHIFT) - 1)) as f32 * BIN_SCALE;

    (low + (high - low) * fraction).min(MAX_CODE_10)
}

impl SdrPqRows {
    /// Uses `kernel` for mixed spans; the scalar path converts the remaining tail.
    pub fn with_kernel(mut self, kernel: SdrKernel) -> Self {
        self.kernel = Some(kernel);
        self
    }

    /// Dithers at the eight-bit step when the link drops to 8 bpc.
    pub fn with_depth(mut self, depth: Depth) -> Self {
        self.depth = depth;
        self
    }

    /// Converts XRGB8888 words to XRGB2101010 PQ words for pixels starting at the origin.
    pub fn xrgb2101010(&self, src: &[u32], dst: &mut [u32]) {
        self.xrgb2101010_at(src, dst, 0, 0);
    }

    /// Converts the output row `y` starting at column `x`. Dither depends on position only.
    pub fn xrgb2101010_at(&self, src: &[u32], dst: &mut [u32], x: usize, y: usize) {
        assert_eq!(src.len(), dst.len());
        let row = dither::window(0, y);

        convert_spans_at(
            src,
            dst,
            |pixel, dst, offset| self.fill(pixel, dst, x + offset, &row),
            |src, dst, offset| {
                let from = x + offset;
                let window: Window = std::array::from_fn(|lane| row[(from + lane) % dither::TILE]);
                let done = self.kernel.map_or(0, |kernel| {
                    let eight = self.depth == Depth::Eight;

                    let tables = (&self.decode, &self.matrix, &self.codes[..]);

                    kernel(src, dst, tables, &window, eight)
                });

                for (index, (&pixel, out)) in src[done..].iter().zip(&mut dst[done..]).enumerate() {
                    *out = self.packed(pixel, window[(done + index) % dither::TILE]);
                }
            },
        );
    }

    /// Unrounded PQ10 codes of one pixel.
    fn signal(&self, pixel: u32) -> Rgb {
        let [red, green, blue] = channels(pixel);
        let light: Rgb = std::array::from_fn(|channel| {
            self.contributions[0][red][channel]
                + self.contributions[1][green][channel]
                + self.contributions[2][blue][channel]
        });

        light.map(|value| interpolate(&self.codes, value))
    }

    /// Scalar conversion of one pixel with dither `offset`; the kernel reproduces it.
    fn packed(&self, pixel: u32, offset: f32) -> u32 {
        pack(
            self.signal(pixel)
                .map(|code| dither::quantize(code, offset, self.depth)),
        )
    }

    /// Fills a flat span at columns from `x` on: one 16-pixel pattern, repeated.
    fn fill(&self, pixel: u32, dst: &mut [u32], x: usize, row: &Window) {
        let signal = self.signal(pixel);
        let pattern: [u32; dither::TILE] = std::array::from_fn(|lane| {
            let offset = row[(x + lane) % dither::TILE];

            pack(signal.map(|code| dither::quantize(code, offset, self.depth)))
        });

        for chunk in dst.chunks_mut(dither::TILE) {
            chunk.copy_from_slice(&pattern[..chunk.len()]);
        }
    }
}
