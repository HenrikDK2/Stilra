//! Panel requests that name a window by its foreign toplevel handle.

use crate::render::animation::peek::AnimationPeekState as _;
use crate::state::State;
use wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1 as wlr;
use wayland_server::{Client, DisplayHandle, Resource};
use wm_shell_proto::Data;

/// Peeks the window behind a foreign toplevel handle of the panel (0 ends the peek).
pub(super) fn panel_peek(
    state: &mut State,
    client: &Client,
    display: &DisplayHandle,
    toplevel: u32,
) {
    // The zero id names no object, so it resolves to no window.
    let id = toplevel_key(client, display, toplevel).and_then(|(surface, generation)| {
        state
            .surfaces
            .iter()
            .any(|s| s.id == surface && s.map_generation == generation && s.mapped)
            .then_some(surface)
    });

    state.peek_window(id);
}

/// The surface and map generation behind a panel's foreign toplevel handle. The handle's user data
/// is `wm_shell_proto`'s `Data`, the wrapper of the crate that creates the handles.
pub(super) fn toplevel_key(
    client: &Client,
    display: &DisplayHandle,
    toplevel: u32,
) -> Option<(u32, u64)> {
    let handle = client
        .object_from_protocol_id::<wlr::ZwlrForeignToplevelHandleV1>(display, toplevel)
        .ok()?;

    handle.data::<Data<(u32, u64)>>().map(|d| d.0)
}

#[cfg(feature = "unit-tests")]
mod tests;
