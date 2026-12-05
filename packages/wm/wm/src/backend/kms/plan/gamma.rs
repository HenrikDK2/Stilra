//! Hardware `GAMMA_LUT` of the SDR color tuning.
//!
//! Brightness, night light and an ICC tone response are per-channel curves, so
//! one CRTC lookup table holds them and the compositor skips its software SDR
//! stage. Display primaries (ICC) and vividness mix channels and need `CTM`
//! with a degamma table: those tunings stay on the software stage.
//!
//! Only the dry run reads this plan; the live commit never sets the property.

use crate::render::{output_icc::read_profile, sdr_output};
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
pub(super) fn plan(tuning: &ColorTuning, size: u32) -> Option<GammaLut> {
    if size < 2 {
        return None;
    }

    let profile = read_profile(tuning);

    if !sdr_output::needed(tuning, &profile) || mixes_channels(tuning, &profile) {
        return None;
    }

    let kelvin = tuning
        .night
        .as_ref()
        .map(|night| f32::from(night.kelvin))
        .filter(|kelvin| *kelvin < NEUTRAL_KELVIN);

    let transform = sdr_output::transform(tuning, kelvin, &profile);
    let correction = profile.as_ref().and_then(IccProfile::gamma22_correction);

    let entries = (0..size)
        .map(|index| {
            let level = index as f32 / (size - 1) as f32;
            let output = transform.pixel([level; 3]);

            std::array::from_fn(|channel| {
                let signal = match &correction {
                    Some(tables) => corrected(&tables[channel], output[channel]),
                    None => output[channel],
                };

                (signal.clamp(0., 1.) * MAX_CODE).round() as u16
            })
        })
        .collect();

    Some(GammaLut { entries })
}

/// The tuning needs a matrix, which a per-channel table cannot hold.
fn mixes_channels(tuning: &ColorTuning, profile: &Option<IccProfile>) -> bool {
    let wide_display = profile
        .as_ref()
        .is_some_and(|profile| !is_srgb(profile.primaries()));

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
        let at = |index: usize| {
            let [red, green, blue] = self.entries[index];

            format!("{red},{green},{blue}")
        };

        println!(
            "GAMMA_LUT id={id} entries={} first={} mid={} last={}",
            self.entries.len(),
            at(0),
            at(self.entries.len() / 2),
            at(self.entries.len() - 1),
        );
    }
}
