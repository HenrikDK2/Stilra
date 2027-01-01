//! SDR output stage: brightness, night light and ICC profile on outputs that
//! show plain 8-bit sRGB (headless, KMS without hardware LUTs).
//!
//! Vulkan applies the stage in the display pass; captures read the untuned
//! composed image. Vividness stretches sRGB toward the display gamut, so it
//! acts only together with an ICC profile of a wider display.

use crate::output::output_scale::mixed_hdr;
use crate::render::night_light::night_temperature;
use crate::render::views::frame::ViewsFrameState as _;
use crate::state::State;
pub(crate) use wm_kms::sdr::needed;
pub(crate) use wm_kms::sdr::needed_now;
use wm_kms::sdr::read_profile;
pub(crate) use wm_kms::sdr::transform;
pub(crate) use wm_view_model::sdr_stage::SdrOutput;

use wm_core::config::ColorTuning;

/// Starts, updates or stops the stage for `tuning`; PQ outputs never use it.
pub(crate) fn configure(state: &mut State, tuning: &ColorTuning) {
    super::sdr_hardware::unpark(state);
    let before = state.render.sdr_output.as_deref().map(SdrOutput::config);
    configure_stage(state, tuning);
    let changed = state.render.sdr_output.as_deref().map(SdrOutput::config) != before;
    super::sdr_hardware::offer(state, changed);
}

fn configure_stage(state: &mut State, tuning: &ColorTuning) {
    if state.render.output_color.is_some() && !mixed_hdr(state) {
        state.render.sdr_output = None;
        state.render.sdr_source = None;

        return;
    }

    let profile = read_profile(tuning);
    // opt-switch: owner=lead since=2026-12-17 untested
    let effective = stilra_sys::opt!("sdr-stage-effective");

    let wanted = if effective {
        state.render.sdr_source = Some((tuning.clone(), profile.clone()));
        needed_now(tuning, &profile, night_temperature(state).is_some())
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

    let temperature = night_temperature(state);

    state.render.sdr_output = Some(Box::new(SdrOutput::new(
        tuning.clone(),
        temperature,
        profile,
    )));
    state.dirty.add(state.drawn_area());
}

/// Applies the night light color temperature and repaints the output.
pub(crate) fn set_temperature(state: &mut State, kelvin: Option<f32>) {
    // opt-switch: owner=lead since=2026-12-17 untested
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
