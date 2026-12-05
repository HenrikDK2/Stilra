//! Dry-run CRTC gamma tables for SDR output tuning.

use crate::render::sdr_output;
use stilra_color::{IccProfile, NEUTRAL_KELVIN, Primaries};
use wm_core::config::ColorTuning;

/// Largest 16-bit table code.
const MAX_CODE: f32 = 65535.;

/// Largest 8-bit table code, as a float.
const MAX_CODE_8: f32 = 255.;

pub(super) struct GammaLut {
    pub entries: Vec<[u16; 3]>,
}

/// The table for a CRTC with `size` entries, or `None` when the tuning is neutral
/// or needs the software stage. A configured night light shows its on state.
pub(super) fn plan(
    tuning: &ColorTuning,
    profile: &Option<IccProfile>,
    size: u32,
) -> Option<GammaLut> {
    if !sdr_output::needed(tuning, profile) {
        return None;
    }

    let transform = sdr_output::transform(tuning, temperature(tuning), profile);
    Some(output_table(profile, size, |signal| {
        transform.pixel([signal; 3])
    }))
}

pub(super) fn temperature(tuning: &ColorTuning) -> Option<f32> {
    tuning
        .night
        .as_ref()
        .map(|night| f32::from(night.kelvin))
        .filter(|kelvin| *kelvin < NEUTRAL_KELVIN)
}

pub(super) fn linear_output(
    tuning: &ColorTuning,
    profile: &Option<IccProfile>,
    size: u32,
) -> GammaLut {
    let brightness = f32::from(tuning.brightness) / 100.;
    output_table(profile, size, |light| {
        [(light * brightness).powf(1. / 2.2); 3]
    })
}

fn output_table(
    profile: &Option<IccProfile>,
    size: u32,
    convert: impl Fn(f32) -> [f32; 3],
) -> GammaLut {
    let correction = profile.as_ref().and_then(IccProfile::gamma22_correction);

    table(size, |level| {
        let signal = convert(level);

        match &correction {
            Some(tables) => {
                std::array::from_fn(|channel| corrected(&tables[channel], signal[channel]))
            }
            None => signal,
        }
    })
}

pub(super) fn table(size: u32, convert: impl Fn(f32) -> [f32; 3]) -> GammaLut {
    let entries = (0..size)
        .map(|index| {
            let level = index as f32 / (size - 1) as f32;
            convert(level).map(|signal| (signal.clamp(0., 1.) * MAX_CODE).round() as u16)
        })
        .collect();

    GammaLut { entries }
}

/// The tuning needs a matrix, which a per-channel table cannot hold.
pub(super) fn mixes_channels(tuning: &ColorTuning, profile: &Option<IccProfile>) -> bool {
    let wide_display = profile
        .as_ref()
        .is_some_and(|profile| profile.has_lut() || !is_srgb(profile.primaries()));

    wide_display || (profile.is_some() && tuning.vividness > 0)
}

/// Measured sRGB chromaticities of red, green and blue.
const SRGB_XY: [[f32; 2]; 3] = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]];

/// Largest chromaticity error still treated as sRGB: profile colorants carry
/// four digits and a D50 adaptation.
const SRGB_TOLERANCE: f32 = 0.01;

fn is_srgb(primaries: Primaries) -> bool {
    match primaries {
        Primaries::Srgb => true,
        Primaries::Custom(xy) => xy.iter().zip(SRGB_XY).all(|(measured, wanted)| {
            measured
                .iter()
                .zip(wanted)
                .all(|(a, b)| (a - b).abs() <= SRGB_TOLERANCE)
        }),
        _ => false,
    }
}

/// Device signal for `signal` through an 8-bit correction table, interpolated.
fn corrected(table: &[u8; 256], signal: f32) -> f32 {
    let position = signal.clamp(0., 1.) * MAX_CODE_8;
    let low = position.floor() as usize;
    let high = (low + 1).min(table.len() - 1);
    let fraction = position - low as f32;
    let code = f32::from(table[low]) * (1. - fraction) + f32::from(table[high]) * fraction;

    code / MAX_CODE_8
}

impl GammaLut {
    /// One dry-run line: table size and the first, middle and last entries.
    pub fn print(&self, id: u32) {
        self.print_property("GAMMA_LUT", id);
    }

    pub fn print_property(&self, key: &str, id: u32) {
        let at = |index: usize| {
            let [red, green, blue] = self.entries[index];

            format!("{red},{green},{blue}")
        };

        println!(
            "{key} id={id} entries={} first={} mid={} last={} bytes={}",
            self.entries.len(),
            at(0),
            at(self.entries.len() / 2),
            at(self.entries.len() - 1),
            self.entries.len() * 8,
        );
    }
}
