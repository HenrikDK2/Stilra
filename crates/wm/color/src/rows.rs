//! Row converters own a transform and allocate tables once at construction.
//! Native u32 pixel words use DRM bit layout. X bits are written as zero.
//! The specialized path combines decoded light with a 3×3 matrix before PQ quantization.
//! One table bin spans at most 1/128 relative luminance (below one PQ10
//! code across ST 2084); rounding can change the output by one code.
//! HLG's OOTF, tone mapping and chroma compression couple RGB components.
//! Baking those operations into a single lookup requires a 3D LUT.
mod argb;
use crate::spans::convert_spans;
use crate::{Rgb, Transfer, Transform, apply};

/// ARGB channels are premultiplied in signal space. The opaque backdrop is
/// destination-linear RGB in nits, already mapped to the display.
#[derive(Clone, Copy)]
pub enum Input {
    Xrgb,
    /// Blend mixed SDR/HDR layers by coverage in destination-linear light before encoding.
    ArgbOver(Rgb),
}

fn channels(pixel: u32) -> [usize; 3] {
    [16, 8, 0].map(|shift| ((pixel >> shift) & 255u32) as usize)
}
fn pack([r, g, b]: [u32; 3]) -> u32 {
    (r << 20) | (g << 10) | b
}

// Positive IEEE floats, ten mantissa bits per exponent. Collapse the tail below
// 2^-32 nits into a linear segment to zero.
const SHIFT: u32 = 13;
const BASE: u32 = (127 - 32) << 10;
struct Table {
    values: Vec<f32>,
}
impl Table {
    fn new(max: f32, f: impl Fn(f32) -> f32) -> Self {
        let last = (max.to_bits() >> SHIFT).max(BASE) + 1;
        Self {
            values: (BASE..=last)
                .map(|i| f(f32::from_bits(i << SHIFT)))
                .collect(),
        }
    }
    fn get(&self, x: f32) -> f32 {
        let bits = x.max(0.).to_bits();
        let bin = bits >> SHIFT;
        if bin < BASE {
            return self.values[0] * (x.max(0.) / f32::from_bits(BASE << SHIFT));
        }
        let i = ((bin - BASE) as usize).min(self.values.len() - 2);
        let frac = (bits & ((1 << SHIFT) - 1)) as f32 / (1 << SHIFT) as f32;
        self.values[i] + frac * (self.values[i + 1] - self.values[i])
    }
}
/// Decode, premultiplied decode, tone-map and encode tables, respectively.
pub type HdrTables<'a> = (&'a [f32], &'a [f32], &'a [f32], &'a [f32]);
/// Returns the length of the converted prefix for a shared-primaries PQ transform.
pub type HdrKernel = fn(&[u32], &mut [u32], HdrTables<'_>, Rgb, f32, Option<Rgb>) -> usize;
pub struct Rows {
    t: Transform,
    kernel: Option<HdrKernel>,
    decode: Vec<f32>,
    backdrop: Vec<f32>,
    straight_decode: Vec<f32>,
    encode: Table,
    tone: Option<Table>,
}
impl Transform {
    pub fn rows(&self) -> Rows {
        self.input_rows(256, 255)
    }
    /// Read native XRGB2101010 or premultiplied ARGB2101010 words.
    pub fn rows10(&self) -> Rows {
        self.input_rows(1024, 3)
    }
    fn input_rows(&self, levels: usize, alpha_max: usize) -> Rows {
        let max = if self.dst.kind == Transfer::Hlg {
            1.
        } else if self.dst.kind == Transfer::Pq {
            10000.
        } else {
            self.dst.peak
        };
        Rows {
            t: self.clone(),
            kernel: None,
            straight_decode: (0..levels * (alpha_max + 1))
                .map(|i| {
                    self.src.decode(
                        ((i % levels) as f32 * alpha_max as f32
                            / ((levels - 1) * (i / levels).max(1)) as f32)
                            .min(1.),
                    )
                })
                .collect(),
            decode: (0..levels)
                .map(|i| self.src.decode(i as f32 / (levels - 1) as f32))
                .collect(),
            backdrop: (0..1024)
                .map(|i| self.dst.decode(i as f32 / 1023.))
                .collect(),
            encode: Table::new(max, |x| self.dst.encode(x)),
            tone: self.tone.as_ref().map(|t| Table::new(10000., |v| t.map(v))),
        }
    }
    /// Available for opaque SDR with a nonnegative, white-preserving conversion
    /// fitting a PQ destination. Generic tone/gamut operations are then redundant.
    pub fn sdr_pq_rows(&self) -> Option<SdrPqRows> {
        if !matches!(self.src.kind, Transfer::Srgb | Transfer::Gamma22)
            || self.dst.kind != Transfer::Pq
            || self.tone.is_some()
            || self.src.white > self.dst.peak
            || !self
                .matrix
                .iter()
                .all(|r| r.iter().all(|x| *x >= 0.) && (r.iter().sum::<f32>() - 1.).abs() < 1e-6)
        {
            return None;
        }
        let decode = std::array::from_fn(|i| self.src.decode(i as f32 / 255.));
        let last = (self.src.white.to_bits() >> CODE_SHIFT).max(CODE_BASE) + 2;
        let codes = (CODE_BASE..=last)
            .map(|b| {
                let midpoint = f32::from_bits((b << CODE_SHIFT) + (1 << (CODE_SHIFT - 1)));
                (self.dst.encode(midpoint) * 1023.).round() as i32
            })
            .collect();
        Some(SdrPqRows {
            contributions: std::array::from_fn(|c| decode.map(|v| self.matrix.map(|r| r[c] * v))),
            decode,
            matrix: self.matrix,
            kernel: None,
            codes,
        })
    }
}
impl Rows {
    /// Decode a PQ output pixel for linear-light composition.
    pub fn backdrop(&self, p: u32) -> Rgb {
        [20, 10, 0].map(|s| self.backdrop[((p >> s) & 1023u32) as usize])
    }
    pub fn with_kernel(mut self, kernel: HdrKernel) -> Self {
        if self.t.src.kind == Transfer::Pq
            && self.t.dst.kind == Transfer::Pq
            && self.t.matrix == crate::ID
            && self.t.dst.y.iter().all(|w| *w >= 0.)
        {
            self.kernel = Some(kernel);
        }
        self
    }

    fn pixel(&self, pixel: u32, input: Input, keep_alpha: bool) -> Rgb {
        let t = &self.t;
        let levels = self.decode.len();
        let (c, coverage, max) = if levels == 1024 {
            (
                [20, 10, 0].map(|s| ((pixel >> s) & 1023u32) as usize),
                pixel >> 30,
                3,
            )
        } else {
            (channels(pixel), pixel >> 24, 255)
        };
        let (alpha, back) = match input {
            Input::Xrgb => (max, [0.; 3]),
            Input::ArgbOver(back) => (coverage, back),
        };
        if t.identity && alpha == max {
            return c.map(|i| i as f32 / (levels - 1) as f32);
        }
        let a = alpha as f32 / max as f32;
        let mut light = if alpha == 0 {
            back
        } else {
            let decoded = if alpha == max {
                c.map(|i| self.decode[i])
            } else {
                // Coverage selects a predecoded straight-signal table.
                c.map(|i| self.straight_decode[alpha as usize * levels + i])
            };
            let rgb = apply(t.matrix, t.src.display_light(decoded));
            let mapped = if t.identity {
                rgb
            } else {
                t.map_light_with(
                    rgb,
                    self.tone
                        .as_ref()
                        .map(|lut| lut.get(crate::dot(t.dst.y, rgb))),
                )
            };
            if alpha == max || keep_alpha {
                mapped
            } else {
                std::array::from_fn(|i| a * mapped[i] + (1. - a) * back[i])
            }
        };
        light = t.dst.encode_input(light);
        light.map(|v| self.encode.get(v))
    }
    pub fn xrgb2101010(&self, src: &[u32], dst: &mut [u32], input: Input) {
        assert_eq!(src.len(), dst.len());
        convert_spans(
            src,
            dst,
            |p| {
                pack(
                    self.pixel(p, input, false)
                        .map(|v| (v * 1023.).round() as u32),
                )
            },
            |src, dst| {
                let done = match self.kernel {
                    Some(f) => f(
                        src,
                        dst,
                        (
                            &self.decode,
                            &self.straight_decode,
                            self.tone.as_ref().map_or(&[], |t| t.values.as_slice()),
                            &self.encode.values,
                        ),
                        self.t.dst.y,
                        self.t.dst.peak,
                        match input {
                            Input::Xrgb => None,
                            Input::ArgbOver(back) => Some(back),
                        },
                    ),
                    _ => 0,
                };
                for (&p, d) in src[done..].iter().zip(&mut dst[done..]) {
                    *d = pack(
                        self.pixel(p, input, false)
                            .map(|v| (v * 1023.).round() as u32),
                    );
                }
            },
        );
    }
    pub fn rgb16(&self, src: &[u32], dst: &mut [[u16; 3]], input: Input) {
        assert_eq!(src.len(), dst.len());
        for (&p, d) in src.iter().zip(dst) {
            *d = self
                .pixel(p, input, false)
                .map(|v| (v * 65535.).round() as u16);
        }
    }
}
const CODE_SHIFT: u32 = 16;
const CODE_BASE: u32 = (127 - 32) << 7;
pub struct SdrPqRows {
    contributions: [[Rgb; 256]; 3],
    decode: [f32; 256],
    matrix: [Rgb; 3],
    codes: Vec<i32>,
    kernel: Option<SdrKernel>,
}
/// Returns the length of the converted prefix.
pub type SdrKernel = fn(&[u32], &mut [u32], &[f32; 256], &[Rgb; 3], &[i32]) -> usize;
impl SdrPqRows {
    pub fn with_kernel(mut self, kernel: SdrKernel) -> Self {
        self.kernel = Some(kernel);
        self
    }
    pub fn xrgb2101010(&self, src: &[u32], dst: &mut [u32]) {
        assert_eq!(src.len(), dst.len());
        convert_spans(
            src,
            dst,
            |p| self.packed(p),
            |src, dst| {
                let done = self
                    .kernel
                    .map_or(0, |f| f(src, dst, &self.decode, &self.matrix, &self.codes));
                for (&p, d) in src[done..].iter().zip(&mut dst[done..]) {
                    *d = self.packed(p);
                }
            },
        );
    }
    fn packed(&self, p: u32) -> u32 {
        let [r, g, b] = channels(p);
        let rgb: Rgb = std::array::from_fn(|c| {
            self.contributions[0][r][c] + self.contributions[1][g][c] + self.contributions[2][b][c]
        });
        pack(rgb.map(|v| {
            let index = (v.to_bits() >> CODE_SHIFT).saturating_sub(CODE_BASE);
            self.codes[index as usize] as u32
        }))
    }
}
/// Quantize a normalized signal with a fixed 4×4 Bayer threshold.
pub fn dither8(v: f32, x: usize, y: usize) -> u8 {
    const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (v.clamp(0., 1.) * 255. + (BAYER[y % 4][x % 4] as f32 + 0.5) / 16.) as u8
}
