//! Row converters borrow a transform and allocate tables once at construction.
//! Native u32 pixel words use DRM bit layout. X bits are written as zero.
//! The specialized path folds decode, white scale and matrix coefficients into
//! nine 256-entry tables. PQ quantization follows the sum in linear light.
//! One table bin spans at most 1/1024 relative luminance (below 0.12 PQ10
//! codes across ST 2084); rounding can change the output by one code.
//! HLG's OOTF, tone mapping and chroma compression couple RGB components.
//! Baking those operations into a single lookup requires a 3D LUT.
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
pub struct Rows<'a> {
    t: &'a Transform,
    decode: [f32; 256],
    straight_decode: Vec<f32>,
    encode: Table,
    tone: Option<Table>,
}
impl Transform {
    pub fn rows(&self) -> Rows<'_> {
        let max = if self.dst.kind == Transfer::Hlg {
            1.
        } else {
            self.dst.peak
        };
        Rows {
            t: self,
            straight_decode: (0..65536)
                .map(|i| {
                    self.src
                        .decode(((i % 256) as f32 / ((i / 256) as u32).max(1) as f32).min(1.))
                })
                .collect(),
            decode: std::array::from_fn(|i| self.src.decode(i as f32 / 255.)),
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
        let contributions = std::array::from_fn(|c| {
            std::array::from_fn(|i| {
                let v = self.src.decode(i as f32 / 255.);
                self.matrix.map(|r| r[c] * v)
            })
        });
        let last = (self.src.white.to_bits() >> SHIFT).max(BASE) + 2;
        let codes = (BASE..=last)
            .map(|b| {
                let midpoint = f32::from_bits((b << SHIFT) + (1 << (SHIFT - 1)));
                (self.dst.encode(midpoint) * 1023.).round() as u16
            })
            .collect();
        Some(SdrPqRows {
            contributions,
            codes,
        })
    }
}
impl Rows<'_> {
    fn pixel(&self, pixel: u32, input: Input) -> Rgb {
        let t = self.t;
        let c = channels(pixel);
        let (alpha, back) = match input {
            Input::Xrgb => (255, [0.; 3]),
            Input::ArgbOver(back) => (pixel >> 24, back),
        };
        if t.identity && alpha == 255 {
            return c.map(|i| i as f32 / 255.);
        }
        let a = alpha as f32 / 255.;
        let mut light = if alpha == 0 {
            back
        } else {
            let decoded = if alpha == 255 {
                c.map(|i| self.decode[i])
            } else {
                // Coverage selects a predecoded straight-signal table.
                c.map(|i| self.straight_decode[alpha as usize * 256 + i])
            };
            let rgb = apply(t.matrix, t.src.display_light(decoded));
            let mapped = t.map_light_with(
                rgb,
                self.tone
                    .as_ref()
                    .map(|lut| lut.get(crate::dot(t.dst.y, rgb))),
            );
            if alpha == 255 {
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
        for (&p, d) in src.iter().zip(dst) {
            *d = pack(self.pixel(p, input).map(|v| (v * 1023.).round() as u32));
        }
    }
    pub fn rgb16(&self, src: &[u32], dst: &mut [[u16; 3]], input: Input) {
        assert_eq!(src.len(), dst.len());
        for (&p, d) in src.iter().zip(dst) {
            *d = self.pixel(p, input).map(|v| (v * 65535.).round() as u16);
        }
    }
}
pub struct SdrPqRows {
    contributions: [[Rgb; 256]; 3],
    codes: Vec<u16>,
}
/// One packed XRGB2101010 word per RGB888 input (64 MiB).
pub struct SdrPqLut {
    pixels: Box<[u32]>,
}
impl SdrPqLut {
    /// Convert opaque SDR pixels, ignoring the high input byte.
    pub fn xrgb2101010(&self, src: &[u32], dst: &mut [u32]) {
        assert_eq!(src.len(), dst.len());
        for (&pixel, out) in src.iter().zip(dst) {
            *out = self.pixels[(pixel & 0x00ff_ffff) as usize];
        }
    }
}
impl SdrPqRows {
    /// Precompute one lookup per pixel. Cache per output transform, outside the render loop.
    pub fn packed_lut(&self) -> SdrPqLut {
        let pixels = (0..1 << 24).map(|p| self.packed(p)).collect();
        SdrPqLut { pixels }
    }
    pub fn xrgb2101010(&self, src: &[u32], dst: &mut [u32]) {
        assert_eq!(src.len(), dst.len());
        for (&p, d) in src.iter().zip(dst) {
            *d = self.packed(p);
        }
    }
    fn packed(&self, p: u32) -> u32 {
        let [r, g, b] = channels(p);
        let [rv, gv, bv] = [
            self.contributions[0][r],
            self.contributions[1][g],
            self.contributions[2][b],
        ];
        pack(std::array::from_fn(|i| {
            let v = rv[i] + gv[i] + bv[i];
            let index = (v.to_bits() >> SHIFT).saturating_sub(BASE);
            self.codes[index as usize] as u32
        }))
    }
}
/// Quantize a normalized signal with a fixed 4×4 Bayer threshold.
pub fn dither8(v: f32, x: usize, y: usize) -> u8 {
    const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (v.clamp(0., 1.) * 255. + (BAYER[y % 4][x % 4] as f32 + 0.5) / 16.) as u8
}
