//! Transfer functions between signal and display light in cd/m².
use crate::matrix::{basis, dot};
use crate::{ColorDescription, Rgb, Transfer};

// SMPTE ST 2084 (PQ) constants.
const PQ_M1: f32 = 2610. / 16384.;
const PQ_M2: f32 = 2523. / 32.;
const PQ_C1: f32 = 3424. / 4096.;
const PQ_C2: f32 = 2413. / 128.;
const PQ_C3: f32 = 2392. / 128.;

/// PQ's absolute luminance ceiling in cd/m².
pub(crate) const PQ_PEAK: f32 = 10000.;

// ITU-R BT.2100 HLG OETF constants.
const HLG_A: f32 = 0.17883277;
const HLG_B: f32 = 0.28466892;
const HLG_C: f32 = 0.5599107;

// ITU-R BT.2100 HLG system gamma: 1.2 + 0.42 * log10(peak / 1000 cd/m²).
const HLG_GAMMA_AT_REFERENCE: f32 = 1.2;
const HLG_GAMMA_SLOPE: f32 = 0.42;
const HLG_REFERENCE_PEAK: f32 = 1000.;
const HLG_MIN_GAMMA: f32 = 0.1;

/// Keeps `1 - beta` nonzero so the HLG black lift stays invertible.
const HLG_MAX_BETA: f32 = 0.999999;

// IEC 61966-2-1 sRGB piecewise curve.
const SRGB_DECODE_KNEE: f32 = 0.04045;
const SRGB_ENCODE_KNEE: f32 = 0.0031308;
const SRGB_LINEAR_SLOPE: f32 = 12.92;
const SRGB_OFFSET: f32 = 0.055;
const SRGB_SCALE: f32 = 1.055;
const SRGB_GAMMA: f32 = 2.4;

const GAMMA22: f32 = 2.2;

/// PQ inverse EOTF: luminance in cd/m² to a signal in 0..=1.
pub fn pq_encode(nits: f32) -> f32 {
    if nits <= 0. {
        return 0.;
    }

    let normalized = (nits.min(PQ_PEAK) / PQ_PEAK).powf(PQ_M1);

    // Center the rational function at unity to retain precision near white.
    let ratio_minus_one = ((PQ_C1 - 1.) + (PQ_C2 - PQ_C3) * normalized) / (1. + PQ_C3 * normalized);

    (PQ_M2 * ratio_minus_one.ln_1p()).exp()
}

/// PQ EOTF: a signal in 0..=1 to luminance in cd/m².
pub fn pq_decode(signal: f32) -> f32 {
    let delta = (signal.clamp(0., 1.).ln() / PQ_M2).exp_m1();
    PQ_PEAK * (((1. - PQ_C1) + delta).max(0.) / ((PQ_C2 - PQ_C3) - PQ_C3 * delta)).powf(1. / PQ_M1)
}

/// One side of a transform: transfer function plus the luminance it is anchored to.
#[derive(Clone)]
pub(crate) struct Curve {
    pub(crate) kind: Transfer,
    /// Reference white in cd/m²; relative transfers map signal 1.0 here.
    pub(crate) white: f32,
    /// Peak display luminance in cd/m².
    pub(crate) peak: f32,
    /// HLG system gamma for `peak`.
    pub(crate) gamma: f32,
    /// HLG black lift for the display's black level, in signal units.
    pub(crate) beta: f32,
    /// Relative luminance weights of the RGB primaries (the XYZ Y row).
    pub(crate) luminance_weights: Rgb,
}

impl Curve {
    /// Requires finite, ordered luminances and a positive reference white.
    pub(crate) fn new(description: &ColorDescription) -> Self {
        let luminance = description.luminance;
        assert!(
            luminance.max.is_finite()
                && luminance.min >= 0.
                && luminance.min < luminance.max
                && luminance.reference_white > 0.
                && luminance.reference_white.is_finite()
        );
        let gamma = (HLG_GAMMA_AT_REFERENCE
            + HLG_GAMMA_SLOPE * (luminance.max / HLG_REFERENCE_PEAK).log10())
        .max(HLG_MIN_GAMMA);
        let beta = (3. * (luminance.min / luminance.max).powf(1. / gamma))
            .sqrt()
            .min(HLG_MAX_BETA);

        Self {
            kind: description.transfer,
            white: luminance.reference_white,
            peak: luminance.max,
            gamma,
            beta,
            luminance_weights: basis(description.primaries).0[1],
        }
    }

    /// Signal to light. Relative transfers return cd/m²; HLG returns scene light in 0..=1.
    pub(crate) fn decode(&self, signal: f32) -> f32 {
        match self.kind {
            Transfer::Linear => signal * self.white,
            Transfer::Gamma22 => signal.powf(GAMMA22) * self.white,
            Transfer::Srgb => {
                (if signal <= SRGB_DECODE_KNEE {
                    signal / SRGB_LINEAR_SLOPE
                } else {
                    ((signal + SRGB_OFFSET) / SRGB_SCALE).powf(SRGB_GAMMA)
                }) * self.white
            }
            Transfer::Pq => pq_decode(signal),
            Transfer::Hlg => {
                let lifted = (1. - self.beta) * signal + self.beta;

                if lifted <= 0.5 {
                    lifted * lifted / 3.
                } else {
                    (((lifted - HLG_C) / HLG_A).exp() + HLG_B) / 12.
                }
            }
        }
    }

    /// Applies the HLG OOTF; other transfers already decode to display light.
    pub(crate) fn display_light(&self, rgb: Rgb) -> Rgb {
        if self.kind != Transfer::Hlg {
            return rgb;
        }

        let luminance = dot(self.luminance_weights, rgb);

        if luminance <= 0. {
            return [0.; 3];
        }

        let gain = self.peak * luminance.powf(self.gamma - 1.);

        rgb.map(|component| component * gain)
    }

    /// Inverts the HLG OOTF; other transfers encode display light directly.
    pub(crate) fn encode_input(&self, rgb: Rgb) -> Rgb {
        if self.kind != Transfer::Hlg {
            return rgb;
        }

        let luminance = dot(self.luminance_weights, rgb);

        if luminance <= 0. {
            return [0.; 3];
        }

        let gain = (luminance / self.peak).powf(1. / self.gamma) / luminance;

        rgb.map(|component| component * gain)
    }

    /// Light from `encode_input` to a signal clamped to 0..=1.
    pub(crate) fn encode(&self, light: f32) -> f32 {
        let relative = light.max(0.) / self.white;

        match self.kind {
            Transfer::Linear => relative,
            Transfer::Gamma22 => relative.powf(1. / GAMMA22),
            Transfer::Srgb => {
                if relative <= SRGB_ENCODE_KNEE {
                    SRGB_LINEAR_SLOPE * relative
                } else {
                    SRGB_SCALE * relative.powf(1. / SRGB_GAMMA) - SRGB_OFFSET
                }
            }
            Transfer::Pq => pq_encode(light),
            Transfer::Hlg => {
                let lifted = if light <= 1. / 12. {
                    (3. * light.max(0.)).sqrt()
                } else {
                    HLG_A * (12. * light - HLG_B).ln() + HLG_C
                };
                (lifted - self.beta) / (1. - self.beta)
            }
        }
        .clamp(0., 1.)
    }
}
