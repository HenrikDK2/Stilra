//! Dock-preview peek request of the trusted panel.

use crate::render::animation::peek::AnimationPeekState as _;
use crate::state::State;
use crate::user_data::Data;
use wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1 as wlr;
use wayland_server::{Client, DisplayHandle, Resource};

/// Peeks the window behind a foreign toplevel handle of the panel (0 ends the peek).
pub(super) fn panel_peek(
    state: &mut State,
    client: &Client,
    display: &DisplayHandle,
    toplevel: u32,
) {
    let id = (toplevel != 0)
        .then(|| {
            let handle = client
                .object_from_protocol_id::<wlr::ZwlrForeignToplevelHandleV1>(display, toplevel)
                .ok()?;
            let &Data((surface, generation)) = handle.data::<Data<(u32, u64)>>()?;

            state
                .surfaces
                .iter()
                .any(|s| s.id == surface && s.map_generation == generation && s.mapped)
                .then_some(surface)
        })
        .flatten();

    state.peek_window(id);
}
