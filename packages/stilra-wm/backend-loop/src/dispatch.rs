use crate::{SeatHost, session::Session};
use wm_backend_display::events as drm;
use wm_kms_plan::plan::Result;
use wm_render::views::ViewsState as _;
use wm_state::State;

pub fn on_token<H: SeatHost>(
    session: &mut Session<'_, H>,
    token: u64,
    state: &mut State,
) -> Result<()> {
    if token == 6 {
        return drm::drm_events(session, state);
    }

    if let Some(head) = session.heads_mut().find(|head| head.repaint == token) {
        return state.in_view(head.output, |state| head.repaint_wake(state));
    }

    if token == crate::hotplug::TOKEN {
        return session.input_nodes_changed(state);
    }

    if token == H::CONNECTORS_TOKEN {
        return Ok(session.power_uevent()?);
    }

    if session.monitors.woke(token)? {
        return Ok(());
    }

    if token == crate::resume::TOKEN {
        return Ok(session.retry_fired()?);
    }

    let Some(slot) = token
        .checked_sub(crate::hotplug::INPUT_TOKEN_BASE)
        .map(|slot| slot as usize)
    else {
        return Ok(());
    };

    session.seat.read_input(slot, state)
}
