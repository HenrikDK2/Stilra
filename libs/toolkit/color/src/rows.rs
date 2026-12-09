//! Row converters own a transform and allocate tables once at construction.
//! Native u32 pixel words use DRM bit layout. X bits are written as zero.
//! The specialized path combines decoded light with a 3×3 matrix before PQ quantization.
//! One table bin spans at most 1/128 relative luminance (below one PQ10
//! code across ST 2084); rounding can change the output by one code.
//! HLG's OOTF, tone mapping and chroma compression couple RGB components.
//! Baking those operations into a single lookup requires a 3D LUT.
mod argb;
mod dither;
mod sdr_pq;
mod table;

use crate::curve::PQ_PEAK;
use crate::spans::convert_spans;
use crate::{Rgb, Transfer, Transform, apply};
pub use dither::{BLUE_NOISE, Depth, TILE, Window, threshold};
pub use sdr_pq::{SdrKernel, SdrPqRows, SdrTables};
use std::sync::OnceLock;
use table::Table;

/// Bit offsets of red, green and blue in 8-bit-per-channel words.
const SHIFTS_8: [u32; 3] = [16, 8, 0];
/// Bit offsets of red, green and blue in 10-bit-per-channel words.
const SHIFTS_10: [u32; 3] = [20, 10, 0];
const ALPHA_SHIFT_8: u32 = 24;
const ALPHA_SHIFT_10: u32 = 30;
const CODE_MASK_8: u32 = 255;
const CODE_MASK_10: u32 = 1023;

/// Largest 10-bit code, as a float scale.
const MAX_CODE_10: f32 = 1023.;
/// Largest 16-bit code, as a float scale.
const MAX_CODE_16: f32 = 65535.;

/// ARGB channels are premultiplied in signal space. The opaque backdrop is
/// destination-linear RGB in nits, already mapped to the display.
#[derive(Clone, Copy)]
pub enum Input {
    Xrgb,
    /// Blend mixed SDR/HDR layers by coverage in destination-linear light.
    ArgbOver(Rgb),
}

/// Native source word layout. Selects code depth and alpha width.
#[derive(Clone, Copy, PartialEq)]
enum PixelFormat {
    /// XRGB8888 or premultiplied ARGB8888.
    Argb8888,
    /// XRGB2101010 or premultiplied ARGB2101010.
    Argb2101010,
}

impl PixelFormat {
    /// Number of codes per color channel.
    fn levels(self) -> usize {
        match self {
            Self::Argb8888 => 256,
            Self::Argb2101010 => 1024,
        }
    }

    /// Largest alpha code; also the number of partial coverage levels plus one.
    fn alpha_max(self) -> u32 {
        match self {
            Self::Argb8888 => 255,
            Self::Argb2101010 => 3,
        }
    }

    /// Alpha code widened to 8 bits.
    fn alpha8(self, pixel: u32) -> u32 {
        match self {
            Self::Argb8888 => pixel >> ALPHA_SHIFT_8,
            Self::Argb2101010 => (pixel >> ALPHA_SHIFT_10) * (255 / 3),
        }
    }
}

/// What `Rows::pixel` does with partial coverage.
#[derive(Clone, Copy, PartialEq)]
enum PartialCoverage {
    /// Mix with the backdrop by coverage in destination-linear light.
    BlendBackdrop,
    /// Return the unblended color; the caller applies coverage.
    Unblended,
}

fn channels(pixel: u32) -> [usize; 3] {
    SHIFTS_8.map(|shift| ((pixel >> shift) & CODE_MASK_8) as usize)
}

fn channels10(pixel: u32) -> [usize; 3] {
    SHIFTS_10.map(|shift| ((pixel >> shift) & CODE_MASK_10) as usize)
}

fn pack([red, green, blue]: [u32; 3]) -> u32 {
    (red << SHIFTS_10[0]) | (green << SHIFTS_10[1]) | blue
}

/// Packs a normalized signal as XRGB2101010.
fn quantize10(signal: Rgb) -> u32 {
    pack(signal.map(|value| (value * MAX_CODE_10).round() as u32))
}

/// Decode, premultiplied decode, tone-map and encode tables, respectively.
pub type HdrTables<'a> = (&'a [f32], &'a [f32], &'a [f32], &'a [f32]);

/// Named view of [`HdrTables`], in the same order. Converts with `into()`.
#[derive(Clone, Copy)]
pub struct HdrLookupTables<'a> {
    /// Opaque signal code to source light.
    pub decode: &'a [f32],
    /// Straight-signal decode per coverage; entry `alpha * levels + code`.
    pub straight_decode: &'a [f32],
    /// Tone-map table over light; empty without tone mapping.
    pub tone: &'a [f32],
    /// Destination light to signal.
    pub encode: &'a [f32],
}

impl<'a> From<HdrLookupTables<'a>> for HdrTables<'a> {
    fn from(tables: HdrLookupTables<'a>) -> Self {
        (
            tables.decode,
            tables.straight_decode,
            tables.tone,
            tables.encode,
        )
    }
}

/// Returns the length of the converted prefix for a shared-primaries PQ transform.
pub type HdrKernel = fn(&[u32], &mut [u32], HdrTables<'_>, Rgb, f32, Option<Rgb>) -> usize;
pub type HdrOverKernel =
    fn(&[u32], &mut [u32], HdrTables<'_>, Rgb, f32, &[f32], Option<&[u32]>) -> usize;

/// General row converter with precomputed tables for one transform and pixel format.
pub struct Rows {
    transform: Transform,
    format: PixelFormat,
    /// Set only for PQ-to-PQ transforms the kernel can reproduce.
    kernel: Option<HdrKernel>,
    over_kernel: Option<HdrOverKernel>,
    /// Opaque signal code to source light.
    decode: Vec<f32>,
    /// PQ10 destination code to destination light, for backdrops.
    backdrop: Vec<f32>,
    /// Straight-signal decode per coverage; entry `alpha * levels + code`.
    straight_decode: Vec<f32>,
    encode: Table,
    tone: Option<Table>,
    sdr_argb: OnceLock<Option<Box<[u8]>>>,
}

impl Transform {
    /// Read native XRGB8888 or premultiplied ARGB8888 words.
    pub fn rows(&self) -> Rows {
        self.input_rows(PixelFormat::Argb8888)
    }

    /// Read native XRGB2101010 or premultiplied ARGB2101010 words.
    pub fn rows10(&self) -> Rows {
        self.input_rows(PixelFormat::Argb2101010)
    }

    fn input_rows(&self, format: PixelFormat) -> Rows {
        let levels = format.levels();
        Rows {
            transform: self.clone(),
            format,
            kernel: None,
            over_kernel: None,
            sdr_argb: OnceLock::new(),
            straight_decode: self.straight_decode_table(format),
            decode: (0..levels)
                .map(|code| self.src.decode(code as f32 / (levels - 1) as f32))
                .collect(),
            backdrop: (0..1024)
                .map(|code| self.dst.decode(code as f32 / MAX_CODE_10))
                .collect(),
            encode: Table::new(self.encode_table_limit(), |light| self.dst.encode(light)),
            tone: self
                .tone
                .as_ref()
                .map(|tone| Table::new(PQ_PEAK, |nits| tone.map(nits))),
        }
    }

    /// Entry `alpha * levels + code` decodes the straight signal `code / alpha`.
    /// Alpha 0 reuses alpha 1 so the table stays dense.
    fn straight_decode_table(&self, format: PixelFormat) -> Vec<f32> {
        let levels = format.levels();
        let alpha_max = format.alpha_max() as usize;

        (0..levels * (alpha_max + 1))
            .map(|index| {
                let code = index % levels;
                let alpha = (index / levels).max(1);
                let straight = code as f32 * alpha_max as f32 / ((levels - 1) * alpha) as f32;
                self.src.decode(straight.min(1.))
            })
            .collect()
    }

    /// Largest value the encode table sees: HLG encodes scene light in 0..=1.
    fn encode_table_limit(&self) -> f32 {
        match self.dst.kind {
            Transfer::Hlg => 1.,
            Transfer::Pq => PQ_PEAK,
            _ => self.dst.peak,
        }
    }
}

impl Rows {
    /// Opaque destination code for SDR display light in cd/m².
    pub(crate) fn sdr_code(&self, light: f32) -> u8 {
        (self.encode.get(light) * 255.).round() as u8
    }

    /// Decode a PQ output pixel for linear-light composition.
    pub fn backdrop(&self, pixel: u32) -> Rgb {
        channels10(pixel).map(|code| self.backdrop[code])
    }

    /// Kernels assume PQ in and out, shared primaries, and nonnegative luminance weights.
    pub fn with_kernel(mut self, kernel: HdrKernel) -> Self {
        let transform = &self.transform;

        if transform.src.kind == Transfer::Pq
            && transform.dst.kind == Transfer::Pq
            && transform.matrix == crate::ID
            && transform
                .dst
                .luminance_weights
                .iter()
                .all(|weight| *weight >= 0.)
        {
            self.kernel = Some(kernel);
        }

        self
    }

    /// Converts one pixel to a normalized destination signal.
    fn pixel(&self, pixel: u32, input: Input, partial: PartialCoverage) -> Rgb {
        let transform = &self.transform;
        let levels = self.format.levels();
        let alpha_max = self.format.alpha_max();

        let (codes, coverage) = match self.format {
            PixelFormat::Argb2101010 => (channels10(pixel), pixel >> ALPHA_SHIFT_10),
            PixelFormat::Argb8888 => (channels(pixel), pixel >> ALPHA_SHIFT_8),
        };

        let (alpha, back) = match input {
            Input::Xrgb => (alpha_max, [0.; 3]),
            Input::ArgbOver(back) => (coverage, back),
        };

        if transform.identity && alpha == alpha_max {
            return codes.map(|code| code as f32 / (levels - 1) as f32);
        }

        let opacity = alpha as f32 / alpha_max as f32;

        let mut light = if alpha == 0 {
            back
        } else {
            let decoded = if alpha == alpha_max {
                codes.map(|code| self.decode[code])
            } else {
                // Coverage selects a predecoded straight-signal table.
                codes.map(|code| self.straight_decode[alpha as usize * levels + code])
            };
            let rgb = apply(transform.matrix, transform.src.display_light(decoded));

            let mapped = if transform.identity {
                rgb
            } else {
                let weights = transform.dst.luminance_weights;
                let tone = self.tone.as_ref();
                transform.map_light_with(rgb, tone.map(|lut| lut.get(crate::dot(weights, rgb))))
            };

            if alpha == alpha_max || partial == PartialCoverage::Unblended {
                mapped
            } else {
                std::array::from_fn(|i| opacity * mapped[i] + (1. - opacity) * back[i])
            }
        };
        light = transform.dst.encode_input(light);

        light.map(|value| self.encode.get(value))
    }

    /// Converts to 16-bit normalized RGB, blending partial coverage over the backdrop.
    pub fn rgb16(&self, src: &[u32], dst: &mut [[u16; 3]], input: Input) {
        assert_eq!(src.len(), dst.len());

        for (&pixel, out) in src.iter().zip(dst) {
            *out = self
                .pixel(pixel, input, PartialCoverage::BlendBackdrop)
                .map(|value| (value * MAX_CODE_16).round() as u16);
        }
    }
}

/// Quantize a normalized signal with a fixed 4×4 Bayer threshold.
pub fn dither8(signal: f32, x: usize, y: usize) -> u8 {
    const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (signal.clamp(0., 1.) * 255. + (BAYER[y % 4][x % 4] as f32 + 0.5) / 16.) as u8
}
