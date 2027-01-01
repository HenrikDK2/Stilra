//! Night light fade: timer driven steps instead of a vblank per frame.

use crate::render::views::ViewsState as _;
use crate::state::State;
use crate::trace::Event;
use stilra_color::NEUTRAL_KELVIN;

/// Arms the timer for the earlier of the schedule switch and next fade step.
pub(super) fn night_arm(state: &mut State, now: u64) {
    let night = &state.render.night;
    let step = night.fade.map(|fade| fade.next_ns(night.target, now));
    let at = [night.schedule_ns, step].into_iter().flatten().min();
    let delay = at.map_or(0, |at| at.saturating_sub(now).max(1));

    if let Err(error) = night.timer.set(delay) {
        stilra_log::warn!("app", "night light timer: {error}");
    }
}

/// Moves a running fade to `now`.
pub(crate) fn advance_night(state: &mut State, now: u64) {
    let Some(fade) = state.render.night.fade else {
        return;
    };

    let target = state.render.night.target;
    let done = now >= fade.start_ns + fade.duration_ns;
    let shown = fade.shown(target, now);

    if done {
        state.render.night.fade = None;
    }

    if shown != state.render.night.kelvin {
        set_night_kelvin(state, shown);
    } else if done {
        // The last 25 K step already showed the target: the fade still ends here.
        state
            .trace
            .push(Event::Number("night-kelvin", shown as u64));
    }
}

pub(super) fn set_night_kelvin(wm: &mut State, kelvin: f32) {
    if kelvin == wm.render.night.kelvin {
        return;
    }

    wm.render.night.kelvin = kelvin;
    let shown = (kelvin < NEUTRAL_KELVIN).then_some(kelvin);
    wm.every_view(|state| {
        crate::render::output_color::set_temperature(state, shown);
    });

    if wm.render.night.fade.is_none() {
        wm.trace.push(Event::Number("night-kelvin", kelvin as u64));
    }
}
