//! Which clients count as the trusted panel, shared by the panel and the window list protocols.
use wayland_server::Client;
use wm_state::State;

pub fn is_trusted_panel(state: &State, client: &Client) -> bool {
    client
        .get_data::<wm_capture_ops::policy::Origin>()
        .is_some_and(|origin| {
            state
                .consent
                .policy
                .panel_allowed(origin, state.session.programs.panel_pid())
        })
}
