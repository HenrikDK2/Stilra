//! CRTC color tables that carry the SDR output stage (brightness, night light, ICC
//! profile) on the display hardware instead of the GPU tune pass: `GAMMA_LUT` alone
//! for per-channel tuning, `DEGAMMA_LUT` + `CTM` + `GAMMA_LUT` when it mixes channels.
//!
//! The tables are accepted only when an emulation of the hardware pipeline matches the
//! shader's transfer within [`TOLERANCE`] on 8-bit framebuffer codes; anything else
//! (LUT-based ICC profiles, tone mapping, small tables) keeps the shader.

use crate::plan::{gamma, matrix};
use crate::sdr;
use stilra_color::{IccProfile, Rgb};
use stilra_sys_display::drm::Properties;
use wm_settings::config::ColorTuning;

pub use crate::plan::gamma::GammaLut;

#[cfg(test)]
mod tests;

/// Largest difference to the shader's output signal, in 8-bit codes.
pub const TOLERANCE: f32 = 1.;

/// The CRTC color properties a driver exposes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    /// `GAMMA_LUT_SIZE`.
    pub gamma: u32,
    /// `DEGAMMA_LUT_SIZE`, when `DEGAMMA_LUT` exists.
    pub degamma: Option<u32>,
    /// `CTM` exists.
    pub ctm: bool,
}

impl Caps {
    /// The color properties of a CRTC; `None` without a usable `GAMMA_LUT`.
    pub fn of(props: &Properties) -> Option<Self> {
        matrix::blob(props, "GAMMA_LUT")?;

        Some(Self {
            gamma: matrix::size(props, "GAMMA_LUT_SIZE")?,
            degamma: matrix::blob(props, "DEGAMMA_LUT")
                .and_then(|_| matrix::size(props, "DEGAMMA_LUT_SIZE")),
            ctm: matrix::blob(props, "CTM").is_some(),
        })
    }
}

/// The blobs one tuning writes. `None` members are written as 0 (bypass).
pub struct Tables {
    pub gamma: GammaLut,
    pub degamma: Option<GammaLut>,
    pub ctm: Option<[u64; 9]>,
}

/// The tables showing `tuning` at night light `temperature`, or `None` when the hardware
/// `caps` cannot express it as exactly as the shader does.
pub fn tables(
    tuning: &ColorTuning,
    temperature: Option<f32>,
    profile: &Option<IccProfile>,
    caps: Caps,
) -> Option<Tables> {
    if profile.as_ref().is_some_and(IccProfile::has_lut) {
        return None;
    }

    let transform = sdr::transform(tuning, temperature, profile);
    let correction = profile.as_ref().and_then(IccProfile::gamma22_correction);
    let reference = |rgb: Rgb| {
        let signal = transform.pixel(rgb);

        match &correction {
            Some(tables) => std::array::from_fn(|c| gamma::corrected(&tables[c], signal[c])),
            None => signal,
        }
    };

    let tables = if gamma::mixes_channels(tuning, profile) {
        let (Some(size), true) = (caps.degamma, caps.ctm) else {
            return None;
        };

        Tables {
            gamma: gamma::linear_output(tuning, profile, caps.gamma),
            degamma: Some(gamma::table(size, |signal| [signal.powf(2.2); 3])),
            ctm: Some(matrix::encode(transform.linear_matrix())?),
        }
    } else {
        Tables {
            gamma: gamma::table(caps.gamma, |level| reference([level; 3])),
            degamma: None,
            ctm: None,
        }
    };

    tables.within(reference, TOLERANCE).then_some(tables)
}

/// 8-bit codes sampled per axis: every dark code, then a coarser ramp.
const SAMPLES: [u8; 16] = [
    0, 1, 2, 3, 5, 8, 12, 20, 32, 48, 72, 104, 144, 184, 224, 255,
];

impl Tables {
    /// Largest difference, in 8-bit codes, between the emulated hardware and `reference`
    /// over every gray code and a grid of colors.
    #[cfg(test)]
    pub fn error(&self, reference: impl Fn(Rgb) -> Rgb) -> f32 {
        self.differences(reference).fold(0., f32::max)
    }

    /// No sample differs by more than `tolerance` codes; stops at the first that does.
    fn within(&self, reference: impl Fn(Rgb) -> Rgb, tolerance: f32) -> bool {
        self.differences(reference)
            .all(|difference| difference <= tolerance)
    }

    /// The difference per sample, in 8-bit codes.
    fn differences(&self, reference: impl Fn(Rgb) -> Rgb) -> impl Iterator<Item = f32> {
        let grays = (0..=255u8).map(|code| [code; 3]);
        let grid = SAMPLES.iter().flat_map(|&r| {
            SAMPLES
                .iter()
                .flat_map(move |&g| SAMPLES.map(|b| [r, g, b]))
        });
        // Decoded once, not per sample.
        let matrix = self.ctm.as_ref().map(matrix::decode);

        grays.chain(grid).map(move |codes| {
            let rgb = codes.map(|code| f32::from(code) / 255.);
            let shown = self.mapped(matrix.as_ref(), rgb);
            let wanted = reference(rgb);

            (0..3)
                .map(|c| (shown[c] - wanted[c].clamp(0., 1.)).abs() * 255.)
                .fold(0., f32::max)
        })
    }

    /// What the CRTC shows for framebuffer signal `rgb`: degamma, matrix, gamma, each
    /// table linearly interpolated as the drivers do.
    #[cfg(test)]
    pub fn pixel(&self, rgb: Rgb) -> Rgb {
        let matrix = self.ctm.as_ref().map(matrix::decode);

        self.mapped(matrix.as_ref(), rgb)
    }

    fn mapped(&self, matrix: Option<&[[f32; 3]; 3]>, rgb: Rgb) -> Rgb {
        let light = match &self.degamma {
            Some(table) => std::array::from_fn(|c| sample(table, c, rgb[c])),
            None => rgb,
        };
        let mixed = match matrix {
            Some(m) => std::array::from_fn(|r| (0..3).map(|c| m[r][c] * light[c]).sum()),
            None => light,
        };

        std::array::from_fn(|c| sample(&self.gamma, c, mixed[c]))
    }

    /// `drm_color_lut` bytes of `GAMMA_LUT`.
    pub fn gamma_bytes(&self) -> Vec<u8> {
        lut_bytes(&self.gamma)
    }

    /// `drm_color_lut` bytes of `DEGAMMA_LUT`.
    pub fn degamma_bytes(&self) -> Option<Vec<u8>> {
        self.degamma.as_ref().map(lut_bytes)
    }

    /// `drm_color_ctm` bytes: nine native-endian S31.32 sign-magnitude words.
    pub fn ctm_bytes(&self) -> Option<Vec<u8>> {
        self.ctm
            .map(|words| words.map(u64::to_ne_bytes).as_flattened().to_vec())
    }
}

fn lut_bytes(table: &GammaLut) -> Vec<u8> {
    // Sized once: `flat_map` hides the length from `collect`.
    let mut bytes = Vec::with_capacity(table.entries.len() * 8);

    for &[red, green, blue] in &table.entries {
        for value in [red, green, blue, 0] {
            bytes.extend_from_slice(&value.to_ne_bytes());
        }
    }

    bytes
}

fn sample(table: &GammaLut, channel: usize, signal: f32) -> f32 {
    let last = table.entries.len() - 1;
    let position = signal.clamp(0., 1.) * last as f32;
    let low = (position.floor() as usize).min(last);
    let high = (low + 1).min(last);
    let fraction = position - low as f32;
    let value = |index: usize| f32::from(table.entries[index][channel]) / 65535.;

    value(low) * (1. - fraction) + value(high) * fraction
}
