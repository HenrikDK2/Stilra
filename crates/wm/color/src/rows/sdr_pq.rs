//! Opaque 8-bit SDR to PQ10: per-channel contributions summed in light, then one code lookup.
use super::{MAX_CODE_10, channels, pack};
use crate::spans::convert_spans;
use crate::{Rgb, Transfer, Transform};

// Light bins keep seven mantissa bits per exponent, from 2^-32 nits upward.
const CODE_SHIFT: u32 = 16;
const CODE_BASE: u32 = (127 - 32) << 7;

/// Largest 8-bit code, as a float scale.
const MAX_CODE_8: f32 = 255.;

/// Largest allowed deviation of a matrix row sum from one.
const WHITE_TOLERANCE: f32 = 1e-6;

/// Specialized rows for SDR content on a PQ output; see `Transform::sdr_pq_rows`.
pub struct SdrPqRows {
    /// Destination light from each source channel code: `[channel][code][output channel]`.
    contributions: [[Rgb; 256]; 3],
    /// 8-bit signal code to light in cd/m².
    decode: [f32; 256],
    matrix: [Rgb; 3],
    /// PQ10 code for each light bin; indexed by float bits above `CODE_BASE`.
    codes: Vec<i32>,
    kernel: Option<SdrKernel>,
}

/// Returns the length of the converted prefix.
pub type SdrKernel = fn(&[u32], &mut [u32], &[f32; 256], &[Rgb; 3], &[i32]) -> usize;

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
            codes: self.pq_code_table(),
        })
    }

    /// PQ10 code at each light bin's midpoint, up to reference white.
    fn pq_code_table(&self) -> Vec<i32> {
        let last = (self.src.white.to_bits() >> CODE_SHIFT).max(CODE_BASE) + 2;
        (CODE_BASE..=last)
            .map(|bin| {
                let midpoint = f32::from_bits((bin << CODE_SHIFT) + (1 << (CODE_SHIFT - 1)));
                (self.dst.encode(midpoint) * MAX_CODE_10).round() as i32
            })
            .collect()
    }
}

/// Nonnegative row summing to one, so white maps to white without clipping.
fn is_white_preserving_row(row: &Rgb) -> bool {
    row.iter().all(|weight| *weight >= 0.) && (row.iter().sum::<f32>() - 1.).abs() < WHITE_TOLERANCE
}

impl SdrPqRows {
    /// Uses `kernel` for mixed spans; the scalar path converts the remaining tail.
    pub fn with_kernel(mut self, kernel: SdrKernel) -> Self {
        self.kernel = Some(kernel);
        self
    }

    /// Converts XRGB8888 words to XRGB2101010 PQ words.
    pub fn xrgb2101010(&self, src: &[u32], dst: &mut [u32]) {
        assert_eq!(src.len(), dst.len());
        convert_spans(
            src,
            dst,
            |pixel| self.packed(pixel),
            |src, dst| {
                let done = self.kernel.map_or(0, |kernel| {
                    kernel(src, dst, &self.decode, &self.matrix, &self.codes)
                });

                for (&pixel, out) in src[done..].iter().zip(&mut dst[done..]) {
                    *out = self.packed(pixel);
                }
            },
        );
    }

    /// Scalar conversion of one pixel; the kernel reproduces it.
    fn packed(&self, pixel: u32) -> u32 {
        let [red, green, blue] = channels(pixel);
        let light: Rgb = std::array::from_fn(|channel| {
            self.contributions[0][red][channel]
                + self.contributions[1][green][channel]
                + self.contributions[2][blue][channel]
        });

        pack(light.map(|value| {
            let bin = (value.to_bits() >> CODE_SHIFT).saturating_sub(CODE_BASE);
            self.codes[bin as usize] as u32
        }))
    }
}
