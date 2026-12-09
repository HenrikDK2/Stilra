//! Which surface a client request leaves with pending state, for the callback-only
//! commit fast path (`state/commit_fast.rs`).
//!
//! Every request reaches [`note`] before its handler runs: the `requests!` wrapper calls
//! it, and every hand-written server `Dispatch` impl calls it first. A request on an
//! object bound to a surface marks that surface's pending state dirty, so its next
//! `wl_surface.commit` takes the full apply path. Only `wl_surface.frame` and
//! `wl_surface.commit` leave it clean.
//!
//! Marking is deliberately coarse: every request of a surface-bound object counts,
//! immediate ones included, because a false mark costs one ordinary commit while a
//! missed one would drop client state. Requests on unbound objects that change a
//! surface's pending state through an argument (`wp_presentation.feedback`,
//! `org_kde_kwin_blur_manager.create`/`unset`) mark it in their handler with
//! [`mark`]. The test below keeps both rules complete for new extensions.

use crate::state::State;
use wayland_protocols::xdg::shell::server::xdg_toplevel::XdgToplevel;
use wayland_server::Resource;
use wayland_server::protocol::wl_surface::{self, WlSurface};

/// Marks the surface `object`'s request `opcode` leaves with pending state.
pub(crate) fn note<I: Resource + 'static>(state: &mut State, object: &I, opcode: u16) {
    if let Some(surface) = target(object, opcode) {
        mark(state, &surface);
    }
}

/// Marks `surface`'s pending state dirty: its next commit takes the full apply path.
pub(crate) fn mark(state: &mut State, surface: &WlSurface) {
    if let Some(surface) = state.surface_mut(surface) {
        surface.pending_dirty = true;
    }
}

fn target<I: Resource + 'static>(object: &I, opcode: u16) -> Option<WlSurface> {
    if let Some(surface) = (object as &dyn std::any::Any).downcast_ref::<WlSurface>() {
        return buffers(opcode).then(|| surface.clone());
    }

    bound_surface(object)
}

/// Whether wl_surface request `opcode` changes state a later commit applies.
fn buffers(opcode: u16) -> bool {
    !matches!(
        opcode,
        wl_surface::REQ_FRAME_OPCODE | wl_surface::REQ_COMMIT_OPCODE
    )
}

/// The surface `object` is bound to, from its user data (see `SURFACE_DATA` in the test).
fn bound_surface<I: Resource>(object: &I) -> Option<WlSurface> {
    use crate::handlers::shell::{positioner::Positioner, toplevel::toplevel_surface};

    object
        .data::<WlSurface>()
        .cloned()
        .or_else(|| {
            object
                .data::<(WlSurface, Positioner)>()
                .map(|data| data.0.clone())
        })
        .or_else(|| toplevel_surface(object))
        .or_else(|| {
            object
                .data::<XdgToplevel>()
                .and_then(|toplevel| toplevel_surface(toplevel))
        })
}

#[cfg(test)]
#[path = "pending_tests.rs"]
mod tests;
