//! Which clients count as the trusted panel, shared by the panel and the window list protocols.
use crate::state::State;
use wayland_server::Client;

pub(crate) fn is_trusted_panel(state: &State, client: &Client) -> bool {
    client
        .get_data::<crate::capture::policy::Origin>()
        .is_some_and(|origin| {
            state
                .consent
                .policy
                .panel_allowed(origin, state.session.programs.panel_pid())
        })
}
