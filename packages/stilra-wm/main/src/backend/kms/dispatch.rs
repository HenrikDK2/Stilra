use super::session::Session;
use crate::{render::views::ViewsState as _, state::State};
use wm_kms::plan::Result;

use stilra_sys_display::evdev;
use wm_core::trace::InputId;

mod steps;

#[inline]
fn profile_input(device: &evdev::Device, event: &evdev::InputEvent, slot: usize, id: InputId) {
    stilra_trace::profile::instant!(
        "evdev-input",
        [
            device.event_timestamp_ns(event).unwrap_or(0),
            u64::from(event.kind),
            // EV_KEY includes keyboard input even on routed devices. Only the
            // mouse button range is dispatched as pointer events below.
            if event.kind == 1 && !(272..=279).contains(&event.code) {
                id.value()
            } else {
                u64::from(event.code)
            },
            slot as u64,
        ]
    );
}

pub fn on_token(session: &mut Session<'_>, token: u64, state: &mut State) -> Result<()> {
    if token == 6 {
        return steps::drm::drm_events(session, state);
    }

    if let Some(head) = session.heads_mut().find(|head| head.repaint == token) {
        return state.in_view(head.output, |state| head.repaint_wake(state));
    }

    if token == super::hotplug::TOKEN {
        return session.input_nodes_changed(state);
    }

    if token == wm_kms::connectors::TOKEN {
        return Ok(session.power_uevent()?);
    }

    if session.monitors.woke(token)? {
        return Ok(());
    }

    if token == super::resume::TOKEN {
        return Ok(session.retry_fired()?);
    }

    let Some(slot) = token
        .checked_sub(super::hotplug::INPUT_TOKEN_BASE)
        .map(|slot| slot as usize)
    else {
        return Ok(());
    };

    steps::read_input(&mut session.seat, slot, state)
}
