//! SDR output stage: brightness, night light and ICC profile on outputs that
//! show plain 8-bit sRGB (headless, nested, KMS without hardware LUTs).
//!
//! The composed frame stays untouched, so captures see the untuned image. The
//! stage converts damaged rows into `frame`, which backends present instead of
//! the composed one. Vividness stretches sRGB toward the display gamut, so it
//! acts only together with an ICC profile of a wider display.

use super::output_icc::read_profile;
use crate::state::State;
use std::rc::Rc;
use stilra_color::{ColorDescription, IccProfile, Options, Rows, Transform};
use wm_core::config::ColorTuning;

const BYTES_PER_PIXEL: usize = 4;

pub(crate) struct SdrOutput {
    tuning: ColorTuning,
    profile: Option<IccProfile>,
    /// Night light color temperature in kelvin; `None` is neutral.
    temperature: Option<f32>,
    rows: Rows,
    pub(crate) transform: Transform,
    pub(crate) lut: Rc<[u8; 1024]>,
    /// Per channel remap from converted codes to device codes (ICC tone response).
    correction: Option<[[u8; 256]; 3]>,
    /// Tuned copy of the composed frame, XRGB8888 little endian.
    pub(crate) frame: Vec<u8>,
    input: Vec<u32>,
    output: Vec<u32>,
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
    };

    Transform::new(&content, &display, options)
}

impl SdrOutput {
    pub(crate) fn has_cube(&self) -> bool {
        self.profile.as_ref().is_some_and(IccProfile::has_lut)
    }

    fn new(tuning: ColorTuning, temperature: Option<f32>, profile: Option<IccProfile>) -> Self {
        let transform = transform(&tuning, temperature, &profile);
        let correction = profile.as_ref().filter(|p| !p.has_lut()).and_then(IccProfile::gamma22_correction);
        let lut = Rc::new(std::array::from_fn(|byte| {
            let code = byte / 4;

            match byte % 4 {
                3 => 255,
                channel => correction
                    .as_ref()
                    .map_or(code as u8, |table| table[2 - channel][code]),
            }
        }));

        Self {
            rows: transform.rows(),
            transform,
            correction,
            lut,
            tuning,
            profile,
            temperature,
            frame: Vec::new(),
            input: Vec::new(),
            output: Vec::new(),
        }
    }

    fn rect(&mut self, composed: &[u8], width: usize, area: wm_core::layout::Rect) {
        for y in area.y..area.y + area.h {
            self.span(
                composed,
                y as usize * width + area.x as usize,
                area.w as usize,
            );
        }
    }

    /// Converts `len` pixels starting at pixel `start` of the composed frame.
    fn span(&mut self, composed: &[u8], start: usize, len: usize) {
        let bytes = start * BYTES_PER_PIXEL..(start + len) * BYTES_PER_PIXEL;
        let input = &mut self.input[..len];
        let output = &mut self.output[..len];

        for (word, pixel) in input
            .iter_mut()
            .zip(composed[bytes.clone()].as_chunks::<4>().0)
        {
            *word = u32::from_le_bytes(*pixel);
        }

        self.rows.argb8888(input, output, false);

        let profile = self.profile.as_ref().filter(|profile| profile.has_lut());
        let mut previous = None;
        let mut corrected = [0; 4];

        for (word, pixel) in output.iter().zip(self.frame[bytes].as_chunks_mut::<4>().0) {
            let [blue, green, red, alpha] = word.to_le_bytes();

            if let Some(profile) = profile {
                if previous != Some(*word) {
                    previous = Some(*word);
                    let rgb = [red, green, blue].map(|code| f32::from(code) / 255.);
                    let [red, green, blue] = profile
                        .correct_rgb(rgb, false)
                        .map(|value| (value * 255.).round() as u8);
                    corrected = [blue, green, red, alpha];
                }

                *pixel = corrected;
                continue;
            }

            *pixel = match &self.correction {
                Some(tables) => [
                    tables[2][usize::from(blue)],
                    tables[1][usize::from(green)],
                    tables[0][usize::from(red)],
                    alpha,
                ],
                None => [blue, green, red, alpha],
            };
        }
    }
}

impl State {
    /// The frame backends present: the tuned copy while the SDR stage runs.
    pub fn shown_frame(&self) -> &[u8] {
        match &self.sdr_output {
            Some(output) if output.frame.len() == self.frame.len() => &output.frame,
            _ => &self.frame,
        }
    }
}

/// Starts, updates or stops the stage for `tuning`; PQ outputs never use it.
pub(crate) fn configure(state: &mut State, tuning: &ColorTuning) {
    if state.output_color.is_some() && !state.mixed_hdr() {
        state.sdr_output = None;

        return;
    }

    let profile = read_profile(tuning);

    if !needed(tuning, &profile) {
        if state.sdr_output.take().is_some() {
            state.dirty.add(state.bounds());
        }

        return;
    }

    if let Some(output) = &state.sdr_output
        && output.tuning == *tuning
        && output.profile == profile
    {
        return;
    }

    let temperature = state.night_temperature();

    state.sdr_output = Some(Box::new(SdrOutput::new(
        tuning.clone(),
        temperature,
        profile,
    )));
    state.dirty.add(state.bounds());
}

/// Applies the night light color temperature and repaints the output.
pub(crate) fn set_temperature(state: &mut State, kelvin: Option<f32>) {
    let Some(output) = &mut state.sdr_output else {
        return;
    };

    output.temperature = kelvin;
    output.transform = transform(&output.tuning, kelvin, &output.profile);
    output.rows = output.transform.rows();
    state.dirty.add(state.bounds());
}

/// Converts the damaged rows of the composed frame.
pub(crate) fn convert(state: &mut State) {
    let width = state.w as usize;
    let bounds = state.bounds();
    let mixed = state.mixed_hdr();

    let Some(output) = &mut state.sdr_output else {
        return;
    };

    let full = output.frame.len() != state.frame.len();

    if full {
        output.frame.resize(state.frame.len(), 0);
    }

    if output.input.len() != width {
        output.input.resize(width, 0);
        output.output.resize(width, 0);
    }

    let clips = state
        .outputs
        .iter()
        .filter(|output| !output.hdr)
        .map(|output| output.canvas);
    let targets = mixed
        .then_some(clips)
        .into_iter()
        .flatten()
        .chain((!mixed).then_some(bounds));

    for target in targets {
        if full {
            output.rect(&state.frame, width, target);
        } else {
            for area in state.dirty.iter().map(|area| area.clip(target)) {
                if area.w > 0 && area.h > 0 {
                    output.rect(&state.frame, width, area);
                }
            }
        }
    }
}
