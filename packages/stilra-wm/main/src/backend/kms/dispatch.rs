use super::session::Session;
use crate::{render::views::ViewsState as _, state::State};
use wm_backend_display::events as drm;
use wm_kms::plan::Result;

pub fn on_token(session: &mut Session<'_>, token: u64, state: &mut State) -> Result<()> {
    if token == 6 {
        return drm::drm_events(session, state);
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

    session.seat.read_input(slot, state)
}
