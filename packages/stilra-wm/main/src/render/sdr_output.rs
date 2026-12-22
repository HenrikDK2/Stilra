//! SDR output stage: brightness, night light and ICC profile on outputs that
//! show plain 8-bit sRGB (headless, KMS without hardware LUTs).
//!
//! Vulkan applies the stage in the display pass; captures read the untuned
//! composed image. Vividness stretches sRGB toward the display gamut, so it
//! acts only together with an ICC profile of a wider display.

use crate::state::State;
use std::rc::Rc;
use std::sync::Arc;
use stilra_color::{IccGrid, IccProfile, IccSdr, Rows, Transform};
use wm_kms::sdr::read_profile;
pub(crate) use wm_kms::sdr::{needed, needed_now, transform};

use wm_core::config::ColorTuning;

pub(crate) struct SdrOutput {
    tuning: ColorTuning,
    profile: Option<IccProfile>,
    /// Night light color temperature in kelvin; `None` is neutral.
    temperature: Option<f32>,
    rows: Rows,
    pub(crate) transform: Transform,
    pub(crate) lut: Rc<[u8; 1024]>,
    icc: Option<IccSdr>,
    /// Per channel remap from converted codes to device codes (ICC tone response).
    correction: Option<[[u8; 256]; 3]>,
    codes: Option<[[u8; 4]; 256]>,
}

impl SdrOutput {
    fn new(tuning: ColorTuning, temperature: Option<f32>, profile: Option<IccProfile>) -> Self {
        let transform = transform(&tuning, temperature, &profile);
        let correction = profile
            .as_ref()
            .filter(|p| !p.has_lut())
            .and_then(IccProfile::gamma22_correction);
        let lut = Rc::new(std::array::from_fn(|byte| {
            let code = byte / 4;

            match byte % 4 {
                3 => 255,
                channel => correction
                    .as_ref()
                    .map_or(code as u8, |table| table[2 - channel][code]),
            }
        }));

        let rows = transform.rows();
        let icc = profile.as_ref().and_then(|p| IccSdr::new(p, &transform));
        let codes = independent_codes(&rows, correction.as_ref());

        Self {
            rows,
            transform,
            correction,
            codes,
            lut,
            icc,
            tuning,
            profile,
            temperature,
        }
    }

    pub(crate) fn icc_grid(&self) -> Option<&Arc<IccGrid>> {
        self.icc.as_ref().map(IccSdr::grid)
    }

    /// CRTC tables showing this stage at its current temperature, when `caps` can.
    pub(crate) fn hardware_tables(
        &self,
        caps: super::sdr_hardware::Caps,
    ) -> Option<super::sdr_hardware::Tables> {
        wm_kms::sdr_lut::tables(&self.tuning, self.temperature, &self.profile, caps)
    }

    pub(crate) fn config(&self) -> (ColorTuning, Option<IccProfile>) {
        (self.tuning.clone(), self.profile.clone())
    }

    pub(crate) fn is_config(&self, (tuning, profile): &(ColorTuning, Option<IccProfile>)) -> bool {
        self.tuning == *tuning && self.profile == *profile
    }
}

fn independent_codes(rows: &Rows, correction: Option<&[[u8; 256]; 3]>) -> Option<[[u8; 4]; 256]> {
    let mut codes = rows.opaque_sdr_lut()?;

    if let Some(correction) = correction {
        for entry in &mut codes {
            for (device, code) in correction.iter().rev().zip(entry) {
                *code = device[usize::from(*code)];
            }
        }
    }

    Some(codes)
}

/// Starts, updates or stops the stage for `tuning`; PQ outputs never use it.
pub(crate) fn configure(state: &mut State, tuning: &ColorTuning) {
    super::sdr_hardware::unpark(state);
    let before = state.render.sdr_output.as_deref().map(SdrOutput::config);
    configure_stage(state, tuning);
    let changed = state.render.sdr_output.as_deref().map(SdrOutput::config) != before;
    super::sdr_hardware::offer(state, changed);
}

fn configure_stage(state: &mut State, tuning: &ColorTuning) {
    if state.render.output_color.is_some() && !state.mixed_hdr() {
        state.render.sdr_output = None;
        state.render.sdr_source = None;

        return;
    }

    let profile = read_profile(tuning);
    // opt-switch: owner=lead since=2026-12-17
    let effective = stilra_sys::opt!("sdr-stage-effective");

    let wanted = if effective {
        state.render.sdr_source = Some((tuning.clone(), profile.clone()));
        needed_now(tuning, &profile, state.night_temperature().is_some())
    } else {
        needed(tuning, &profile)
    };

    if !wanted {
        if state.render.sdr_output.take().is_some() {
            state.dirty.add(state.drawn_area());
        }

        return;
    }

    if let Some(output) = &state.render.sdr_output
        && output.tuning == *tuning
        && output.profile == profile
    {
        return;
    }

    let temperature = state.night_temperature();

    state.render.sdr_output = Some(Box::new(SdrOutput::new(
        tuning.clone(),
        temperature,
        profile,
    )));
    state.dirty.add(state.drawn_area());
}

/// Applies the night light color temperature and repaints the output.
pub(crate) fn set_temperature(state: &mut State, kelvin: Option<f32>) {
    // opt-switch: owner=lead since=2026-12-17
    if stilra_sys::opt!("sdr-stage-effective") && follow_temperature(state, kelvin) {
        return;
    }

    let render = &mut state.render;
    let Some(output) = render
        .sdr_output
        .as_deref_mut()
        .or(render.sdr_hardware.parked_mut())
    else {
        return;
    };

    output.temperature = kelvin;
    output.transform = transform(&output.tuning, kelvin, &output.profile);
    output.rows = output.transform.rows();
    output.codes = independent_codes(&output.rows, output.correction.as_ref());

    if let Some(icc) = &mut output.icc {
        icc.set_transform(&output.transform);
    }

    // A fade step keeps the CRTC tables' sizes: no TEST_ONLY.
    super::sdr_hardware::offer(state, false);
    state.dirty.add(state.drawn_area());
}

/// Starts the stage when the night light leaves neutral and drops it when it
/// returns, so a configured but neutral night light keeps direct scanout, overlays
/// and cursor-only flips. An identity stage shows the same pixels as none, so the
/// switch is seamless. `true` when the stage was started or dropped.
fn follow_temperature(state: &mut State, kelvin: Option<f32>) -> bool {
    let Some((tuning, profile)) = &state.render.sdr_source else {
        return false;
    };
    let wanted = needed_now(tuning, profile, kelvin.is_some());
    let shown = state.render.sdr_output.is_some() || state.render.sdr_hardware.parked();

    if wanted == shown {
        return false;
    }

    stilra_sys::opt_active!("sdr-stage-effective");

    let started = wanted.then(|| Box::new(SdrOutput::new(tuning.clone(), kelvin, profile.clone())));
    super::sdr_hardware::unpark(state);
    state.render.sdr_output = started;
    // A started stage goes to the CRTC tables; a dropped one clears them.
    super::sdr_hardware::offer(state, false);
    state.dirty.add(state.drawn_area());

    true
}
