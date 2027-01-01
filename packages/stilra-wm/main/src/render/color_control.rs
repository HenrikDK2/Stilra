//! Runtime color control for the panel: brightness and night light overrides.
//!
//! The config stays the base. An override lives until the next config reload,
//! which clears it, so the config file is the source of truth after an edit.

use super::output_color::apply;
use crate::handlers::desktop::panel::color::PanelColorState as _;
use crate::render::brightness_white::BrightnessWhiteState;
use crate::render::views::ViewsState as _;
use crate::state::State;
pub(crate) use wm_view_model::color_control::ColorControl;
pub(crate) use wm_view_model::color_control::ColorReport;
pub(crate) use wm_view_model::color_control::KELVIN_RANGE;
pub(crate) use wm_view_model::color_control::MIN_BRIGHTNESS;
pub(crate) use wm_view_model::color_control::NightOverride;

/// Temperature of a panel switch-on while the config has no night light.
const DEFAULT_KELVIN: u16 = 3400;

/// Time the temperature takes to change after a panel request.
const REQUEST_FADE: std::time::Duration = std::time::Duration::from_secs(1);

/// Panel color events are global. Use the same primary monitor during every view's turn.
pub(crate) fn panel_color_report(state: &State) -> ColorReport {
    let index = state.displays.monitors.primary(&state.outputs);
    let primary = &state.outputs[index];
    let (monitor, hdr) = state.views.monitor_color(
        primary.id,
        &state.render.color_control.monitor,
        state.render.output_color.is_some(),
    );
    let hdr = state.hdr.per_output.map_or(hdr, |_| primary.hdr);
    state.render.color_control.report_monitor(monitor, hdr)
}

/// Starts the colours of a display that was away for a while with `start`. Brightness and
/// night light stay as the panel set them, the HDR white only for the `same` monitor.
pub(crate) fn keeping_colors(state: &mut State, same: bool, start: impl FnOnce(&mut State)) {
    let control = &mut state.render.color_control;
    let brightness = control.brightness;
    let night = std::mem::take(&mut control.night);
    let white = control.monitor.white.filter(|_| same);
    start(state);

    let control = &mut state.render.color_control;
    control.brightness = brightness;
    control.night = night;
    control.monitor.white = white;
    retune(state);
}

pub(super) fn retune(state: &mut State) {
    let control = &state.render.color_control;
    let Some(base) = control.base().cloned() else {
        return;
    };

    let mut settings = control.overriding(base, state.render.output_color.is_some());

    if control.monitor.white.is_some() {
        settings.white = control.monitor.white;
    }

    apply(state, settings, true);
    state.send_color_state();
}

/// Runtime SDR reference white in nits.
#[cfg(feature = "unit-tests")]
pub(crate) fn set_reference_white(wm: &mut State, nits: u16) {
    wm.trace.push(crate::trace::Event::Number(
        "runtime-white",
        u64::from(nits),
    ));
    wm.every_view(|state| {
        let monitor = &mut state.render.color_control.monitor;
        monitor.white = Some(nits);
        monitor.eased = Default::default();
        retune(state);
    });
}

/// Panel request: SDR white scale in percent; out of range is ignored.
pub(crate) fn set_brightness(wm: &mut State, percent: u32) {
    let Some(percent) = u8::try_from(percent)
        .ok()
        .filter(|percent| (MIN_BRIGHTNESS..=100).contains(percent))
    else {
        return;
    };

    wm.trace.push(crate::trace::Event::Number(
        "panel-brightness",
        u64::from(percent),
    ));

    wm.every_view(|state| {
        // HDR: monitors lock their own brightness, so the request moves SDR white.
        if !state.hdr_brightness(percent) {
            state.render.color_control.brightness = Some(percent);
            retune(state);
        }
    });
}

/// Panel request: night light on at `kelvin` (0 keeps the configured or default
/// temperature) or off. Out of range temperatures are ignored.
pub(crate) fn set_night_light(state: &mut State, on: bool, kelvin: u32) {
    if !on {
        state.render.color_control.night = NightOverride::Off;
        state.every_view(retune);

        return;
    }

    let configured = state
        .render
        .color_control
        .base()
        .and_then(|settings| settings.tuning.night.clone());

    let kelvin = match (kelvin, &configured) {
        (0, Some(night)) => night.kelvin,
        (0, None) => DEFAULT_KELVIN,
        (kelvin, _) => match u16::try_from(kelvin) {
            Ok(kelvin) if KELVIN_RANGE.contains(&kelvin) => kelvin,
            _ => return,
        },
    };

    state.render.color_control.night = NightOverride::On(wm_core::config::NightLight {
        kelvin,
        schedule: None,
        location: None,
        fade: configured.map_or(REQUEST_FADE, |night| night.fade),
    });
    state.every_view(retune);
}
