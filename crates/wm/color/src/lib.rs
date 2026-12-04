//! Display-referred RGB in absolute cd/m². SDR diffuse white follows ITU-R BT.2408.
//! PQ follows SMPTE ST 2084. HLG uses the ITU-R BT.2100 OETF and luminance-dependent
//! display OOTF. Highlight roll-off uses the Hermite EETF in ITU-R BT.2390-7 §5.4.1.
//! RGB bases are normalized to their xy white and adapted with Bradford cone scaling.
#![forbid(unsafe_code)]
mod matrix;
mod rows;
use matrix::{ID, Matrix, apply, basis, conversion, dot};
pub use rows::{Input, Rows, SdrPqRows, dither8};
pub type Rgb = [f32; 3];
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Primaries {
    Srgb,
    DisplayP3,
    Bt2020,
    /// Red, green, blue and white xy pairs.
    Custom([[f32; 2]; 4]),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transfer {
    Gamma22,
    Srgb,
    Pq,
    Hlg,
    Linear,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Luminance {
    pub reference_white: f32,
    pub min: f32,
    pub max: f32,
    pub max_cll: Option<f32>,
    pub max_fall: Option<f32>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorDescription {
    pub primaries: Primaries,
    pub transfer: Transfer,
    pub luminance: Luminance,
}
impl Default for ColorDescription {
    fn default() -> Self {
        Self {
            primaries: Primaries::Srgb,
            transfer: Transfer::Gamma22,
            luminance: Luminance {
                reference_white: 203.,
                min: 0.,
                max: 203.,
                max_cll: None,
                max_fall: None,
            },
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub vividness: f32,
}

const M1: f32 = 2610. / 16384.;
const M2: f32 = 2523. / 32.;
const C1: f32 = 3424. / 4096.;
const C2: f32 = 2413. / 128.;
const C3: f32 = 2392. / 128.;
pub fn pq_encode(nits: f32) -> f32 {
    if nits <= 0. {
        return 0.;
    }
    let p = (nits.min(10000.) / 10000.).powf(M1);
    // Center the rational function at unity to retain precision near white.
    (M2 * (((C1 - 1.) + (C2 - C3) * p) / (1. + C3 * p)).ln_1p()).exp()
}
pub fn pq_decode(signal: f32) -> f32 {
    let delta = (signal.clamp(0., 1.).ln() / M2).exp_m1();
    10000. * (((1. - C1) + delta).max(0.) / ((C2 - C3) - C3 * delta)).powf(1. / M1)
}
const A: f32 = 0.17883277;
const B: f32 = 0.28466892;
const C: f32 = 0.5599107;
#[derive(Clone)]
struct Curve {
    kind: Transfer,
    white: f32,
    peak: f32,
    gamma: f32,
    beta: f32,
    y: Rgb,
}
impl Curve {
    fn new(desc: &ColorDescription) -> Self {
        let l = desc.luminance;
        assert!(
            l.max.is_finite()
                && l.min >= 0.
                && l.min < l.max
                && l.reference_white > 0.
                && l.reference_white.is_finite()
        );
        let gamma = (1.2 + 0.42 * (l.max / 1000.).log10()).max(0.1);
        Self {
            kind: desc.transfer,
            white: l.reference_white,
            peak: l.max,
            gamma,
            beta: (3. * (l.min / l.max).powf(1. / gamma)).sqrt().min(0.999999),
            y: basis(desc.primaries).0[1],
        }
    }
    fn decode(&self, v: f32) -> f32 {
        match self.kind {
            Transfer::Linear => v * self.white,
            Transfer::Gamma22 => v.powf(2.2) * self.white,
            Transfer::Srgb => {
                (if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }) * self.white
            }
            Transfer::Pq => pq_decode(v),
            Transfer::Hlg => {
                let e = (1. - self.beta) * v + self.beta;
                if e <= 0.5 {
                    e * e / 3.
                } else {
                    (((e - C) / A).exp() + B) / 12.
                }
            }
        }
    }
    fn display_light(&self, rgb: Rgb) -> Rgb {
        if self.kind != Transfer::Hlg {
            return rgb;
        }
        let y = dot(self.y, rgb);
        if y <= 0. {
            return [0.; 3];
        }
        let gain = self.peak * y.powf(self.gamma - 1.);
        rgb.map(|v| v * gain)
    }
    fn encode_input(&self, rgb: Rgb) -> Rgb {
        if self.kind != Transfer::Hlg {
            return rgb;
        }
        let y = dot(self.y, rgb);
        if y <= 0. {
            return [0.; 3];
        }
        let gain = (y / self.peak).powf(1. / self.gamma) / y;
        rgb.map(|v| v * gain)
    }
    fn encode(&self, v: f32) -> f32 {
        let x = v.max(0.) / self.white;
        match self.kind {
            Transfer::Linear => x,
            Transfer::Gamma22 => x.powf(1. / 2.2),
            Transfer::Srgb => {
                if x <= 0.0031308 {
                    12.92 * x
                } else {
                    1.055 * x.powf(1. / 2.4) - 0.055
                }
            }
            Transfer::Pq => pq_encode(v),
            Transfer::Hlg => {
                let e = if v <= 1. / 12. {
                    (3. * v.max(0.)).sqrt()
                } else {
                    A * (12. * v - B).ln() + C
                };
                (e - self.beta) / (1. - self.beta)
            }
        }
        .clamp(0., 1.)
    }
}

struct Eetf {
    black: f32,
    span: f32,
    maximum: f32,
    knee: f32,
    lift: f32,
}
impl Eetf {
    fn map(&self, nits: f32) -> f32 {
        let x = ((pq_encode(nits) - self.black) / self.span).clamp(0., 1.);
        let k = self.knee;
        let roll = if x < k {
            x
        } else {
            let t = (x - k) / (1. - k);
            let u = 1. - t;
            u * u * ((1. + 2. * t) * k + t * (1. - k)) + t * t * (3. - 2. * t) * self.maximum
        };
        pq_decode(self.black + self.span * (roll + self.lift * (1. - roll).powi(4)))
    }
}
pub struct Transform {
    src: Curve,
    dst: Curve,
    matrix: Matrix,
    tone: Option<Eetf>,
    identity: bool,
}
impl Transform {
    /// Requires finite physical luminances and nonsingular RGB primaries.
    pub fn new(src: &ColorDescription, dst: &ColorDescription, options: Options) -> Self {
        let mut matrix = conversion(src.primaries, dst.primaries);
        let stretch = if src.primaries == Primaries::Srgb
            && matches!(
                src.transfer,
                Transfer::Gamma22 | Transfer::Srgb | Transfer::Linear
            ) {
            options.vividness.clamp(0., 1.)
        } else {
            0.
        };
        for (row, target) in matrix.iter_mut().zip(ID) {
            for (v, t) in row.iter_mut().zip(target) {
                *v += (t - *v) * stretch;
            }
        }
        let s = Curve::new(src);
        let d = Curve::new(dst);
        let peak = src
            .luminance
            .max_cll
            .filter(|v| v.is_finite() && *v > src.luminance.min)
            .unwrap_or(s.peak)
            .min(10000.);
        let tone = (peak > d.peak).then(|| {
            let black = pq_encode(src.luminance.min);
            let span = pq_encode(peak) - black;
            let maximum = (pq_encode(d.peak) - black) / span;
            Eetf {
                black,
                span,
                maximum,
                knee: 1.5 * maximum - 0.5,
                lift: (pq_encode(dst.luminance.min) - black) / span,
            }
        });
        let identity = src.primaries == dst.primaries
            && src.transfer == dst.transfer
            && tone.is_none()
            && match src.transfer {
                Transfer::Pq => true,
                Transfer::Hlg => s.peak == d.peak && s.beta == d.beta,
                _ => s.white == d.white,
            };
        Self {
            src: s,
            dst: d,
            matrix,
            tone,
            identity,
        }
    }
    pub fn is_identity(&self) -> bool {
        self.identity
    }
    fn map_light(&self, rgb: Rgb) -> Rgb {
        self.map_light_with(rgb, self.tone.as_ref().map(|t| t.map(dot(self.dst.y, rgb))))
    }
    fn map_light_with(&self, mut rgb: Rgb, mapped: Option<f32>) -> Rgb {
        let mut y = dot(self.dst.y, rgb);
        if let Some(mapped) = mapped {
            if y <= 0. {
                return [mapped; 3];
            }
            rgb = rgb.map(|v| v * mapped / y);
            y = mapped;
        }
        let peak = match self.dst.kind {
            Transfer::Pq | Transfer::Hlg => self.dst.peak,
            _ => self.dst.peak.min(self.dst.white),
        };
        if rgb.iter().all(|v| (0. ..=peak).contains(v)) {
            return rgb;
        }
        // Shorten the chroma vector toward equal-luminance neutral.
        let neutral = y.clamp(0., peak);
        let mut scale = 1f32;
        for v in rgb {
            if v < 0. {
                scale = scale.min(neutral / (y - v))
            } else if v > peak {
                scale = scale.min((peak - neutral) / (v - y))
            }
        }
        rgb.map(|v| (neutral + scale * (v - y)).clamp(0., peak))
    }
    /// Straight full-range RGB signal in and out.
    pub fn pixel(&self, rgb: Rgb) -> Rgb {
        if self.identity {
            return rgb;
        }
        let light = self
            .src
            .display_light(rgb.map(|v| self.src.decode(v.clamp(0., 1.))));
        self.dst
            .encode_input(self.map_light(apply(self.matrix, light)))
            .map(|v| self.dst.encode(v))
    }
}
