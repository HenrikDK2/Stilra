//! Night light: applies the schedule and the fade of [`Night`] to the outputs.

use crate::{
    render::night_light::fade::{advance_night, night_arm, set_night_kelvin},
    state::State,
};
use std::io;

use stilra_color::NEUTRAL_KELVIN;
use stilra_time::TimeZone;
use wm_core::config::NightLight;
use wm_view_model::night_light::{Fade, phase_at};
pub(crate) use wm_view_model::night_light::{Night, TOKEN};

mod fade;

const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// Night light temperature shown now; `None` while neutral.
pub(crate) fn night_temperature(state: &State) -> Option<f32> {
    (state.render.night.kelvin < NEUTRAL_KELVIN).then_some(state.render.night.kelvin)
}

/// Applies the night light settings at startup and on reload. The change
/// is immediate; only the schedule switching fades.
pub(crate) fn night_configure(state: &mut State, config: Option<NightLight>) {
    if state.render.night.configured && state.render.night.config == config {
        return;
    }

    state.render.night.configured = true;
    state.render.night.config = config;
    night_update(state, true);
}

/// The schedule switched: recompute the target and fade toward it.
pub(crate) fn night_fired(state: &mut State) -> io::Result<()> {
    if !state.render.night.timer.expired()? {
        return Ok(());
    }

    let now = stilra_sys::time::monotonic_ns();

    if state.render.night.schedule_ns.is_some_and(|at| at <= now) {
        night_update(state, false);
    }

    advance_night(state, now);
    night_arm(state, now);

    Ok(())
}

fn night_update(state: &mut State, instant: bool) {
    let now = stilra_sys::time::monotonic_ns();
    let scale = u64::from(state.render.night.scale);

    let (target, next_change, fade) = match &state.render.night.config {
        Some(night) => {
            let zone = TimeZone::load().unwrap_or_else(|_| TimeZone::utc());
            let phase = phase_at(night, Night::unix_now(), &zone);

            let kelvin = if phase.on {
                f32::from(night.kelvin)
            } else {
                NEUTRAL_KELVIN
            };

            (kelvin, phase.next_change, night.fade)
        }
        None => (NEUTRAL_KELVIN, None, std::time::Duration::ZERO),
    };

    state.render.night.schedule_ns =
        next_change.map(|seconds| now + (seconds * NANOS_PER_SECOND / scale).max(1));

    let duration_ns = fade.as_nanos() as u64 / scale;

    if target == state.render.night.target {
        night_arm(state, now);
        return;
    }

    state.render.night.target = target;

    if instant || duration_ns == 0 {
        state.render.night.fade = None;
        set_night_kelvin(state, target);
    } else {
        let from = state.render.night.kelvin;

        state.render.night.fade = Some(Fade {
            from,
            start_ns: now,
            duration_ns,
        });
    }

    night_arm(state, now);
}

#[cfg(feature = "unit-tests")]
mod tests;
