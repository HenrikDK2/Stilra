//! SDR output stage: brightness, night light and ICC profile on outputs that
//! show plain 8-bit sRGB (headless, KMS without hardware LUTs).
//!
//! The composed frame stays untouched, so captures see the untuned image. The
//! stage converts damaged rows into `frame`, which backends present instead of
//! the composed one. Vividness stretches sRGB toward the display gamut, so it
//! acts only together with an ICC profile of a wider display.

use super::output_icc::read_profile;
use crate::state::State;
use std::rc::Rc;
use std::sync::Arc;
use stilra_color::{ColorDescription, IccGrid, IccProfile, IccSdr, Options, Rows, Transform};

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
    /// Tuned copy of the composed frame, XRGB8888 little endian.
    pub(crate) frame: Vec<u8>,
}

/// The stage changes pixels: dimmed, night shifted or profiled.
pub(crate) fn needed(tuning: &ColorTuning, profile: &Option<IccProfile>) -> bool {
    tuning.brightness < 100 || tuning.night.is_some() || profile.is_some()
}

/// Content (gamma 2.2 sRGB) to output transform of the tuning.
pub(crate) fn transform(
    tuning: &ColorTuning,
    temperature: Option<f32>,
    profile: &Option<IccProfile>,
) -> Transform {
    let content = ColorDescription::default();
    let white = content.luminance.reference_white;

    // Output white is the content white divided by the brightness share, so a
    // signal of 1.0 lands at that share of full drive.
    let output_white = white * 100. / f32::from(tuning.brightness.max(1));
    let mut display = content;
    display.luminance.reference_white = output_white;
    display.luminance.max = output_white.max(white);

    if let Some(profile) = profile {
        display.primaries = profile.primaries();
    }

    let options = Options {
        vividness: f32::from(tuning.vividness) / 100.,
        temperature,
        display: None,
        native: None,
    };

    Transform::new(&content, &display, options)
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
            frame: Vec::new(),
        }
    }

    pub(crate) fn icc_grid(&self) -> Option<&Arc<IccGrid>> {
        self.icc.as_ref().map(IccSdr::grid)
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

impl State {
    /// The frame backends present: the tuned copy while the SDR stage runs.
    pub fn shown_frame(&self) -> &[u8] {
        match &self.render.sdr_output {
            Some(output) if output.frame.len() == self.frame.len() => &output.frame,
            _ => &self.frame,
        }
    }
}

/// Starts, updates or stops the stage for `tuning`; PQ outputs never use it.
pub(crate) fn configure(state: &mut State, tuning: &ColorTuning) {
    if state.render.output_color.is_some() && !state.mixed_hdr() {
        state.render.sdr_output = None;

        return;
    }

    let profile = read_profile(tuning);

    if !needed(tuning, &profile) {
        if state.render.sdr_output.take().is_some() {
            state.dirty.add(state.bounds());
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
    state.dirty.add(state.bounds());
}

/// Applies the night light color temperature and repaints the output.
pub(crate) fn set_temperature(state: &mut State, kelvin: Option<f32>) {
    let Some(output) = &mut state.render.sdr_output else {
        return;
    };

    output.temperature = kelvin;
    output.transform = transform(&output.tuning, kelvin, &output.profile);
    output.rows = output.transform.rows();
    output.codes = independent_codes(&output.rows, output.correction.as_ref());

    if let Some(icc) = &mut output.icc {
        icc.set_transform(&output.transform);
    }

    state.dirty.add(state.bounds());
}
