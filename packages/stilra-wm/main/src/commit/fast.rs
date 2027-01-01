//! Callback-only commits: a commit whose pending state holds nothing but frame
//! callbacks moves them to the committed list and returns. It skips `apply_commit`
//! (import, geometry, damage, feedback, effects) and the subsurface tree walk, so a
//! client running a bufferless frame-callback loop costs a flag test per cycle.
//!
//! Requests mark pending state dirty in `handlers::pending`; the checks here cover
//! state the full path would apply that no client request staged (scale changes,
//! queued dma-buf commits, cached subsurface commits, a floating tile out of date).
//!
//! `WM_TEST_VERIFY_COMMIT=1` (journeys) runs the full path for every commit the fast
//! path would take and panics when it leaves the observable state different from the
//! fast path's result: callbacks moved, nothing else changed.

use crate::commit::fast::digest::FastDigestStateOps as _;
use crate::commit::subsurfaces::SubsurfacesStateOps as _;
use crate::state::lifecycle::cleanup::LifecycleCleanupState as _;
use crate::state::surface_scale::SurfaceScaleState as _;
use crate::state::surface_scale::SurfaceScaleSurface as _;
use crate::state::window::WindowSurface as _;
pub(crate) mod digest;
#[cfg(feature = "unit-tests")]
mod tests;
use super::State;
use super::Surface;
use std::sync::OnceLock;
use wayland_server::protocol::wl_surface::WlSurface;

/// Whether `WM_TEST_VERIFY_COMMIT` asks for both paths on every callback-only commit.
#[inline]
pub(crate) fn verify() -> bool {
    static VERIFY: OnceLock<bool> = OnceLock::new();

    if !stilra_sys::test_switch::ENABLED {
        return false;
    }

    *VERIFY.get_or_init(|| stilra_sys::test_var!("WM_TEST_VERIFY_COMMIT").is_some_and(|v| v == "1"))
}

/// `State` operations of this module.
pub(crate) trait FastStateOps {
    /// Whether committing surface `index` would apply nothing but its frame callbacks.
    fn callbacks_only(&self, index: usize) -> bool;

    /// The fast path: the pending callbacks become due at the next frame.
    fn commit_callbacks(&mut self, index: usize);

    /// Runs `full`, the ordinary commit of `obj`, and panics unless it left the state
    /// the fast path would have.
    fn verify_callbacks_only(&mut self, obj: &WlSurface, full: impl FnOnce(&mut Self));

    /// A floating tile follows the size the client committed; whether it does already.
    fn tile_settled(&self, surface: &Surface) -> bool;
}

impl FastStateOps for State {
    fn callbacks_only(&self, index: usize) -> bool {
        let surface = &self.surfaces[index];

        !surface.staged.dirty
            && quiet(surface)
            && self.shm.copies.in_flight(surface.id) == 0
            && self.scale_settled(index)
            && self.tile_settled(surface)
            && self.subsurfaces_settled(&surface.obj, surface.sub.as_deref())
    }

    fn commit_callbacks(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        surface.frames.committed = surface.frames.callbacks.len();
        crate::profile::surfaces::committed(surface, false);
        self.note_callback_request();
        stilra_sys::event::note_work();
    }

    fn verify_callbacks_only(&mut self, obj: &WlSurface, full: impl FnOnce(&mut Self)) {
        let expected = self.commit_digest(obj, true);
        full(self);
        let actual = self.commit_digest(obj, false);

        assert_eq!(
            expected, actual,
            "callback-only commit fast path diverges from the full commit"
        );
    }

    fn tile_settled(&self, surface: &Surface) -> bool {
        let floating = self.model.floating(surface.id) && !self.model.fullscreen(surface.id);

        !floating
            || match (surface.rect, self.model.rect(surface.id)) {
                (Some(tile), Some(wanted)) => {
                    surface.tile(wanted, true, surface.decoration.border) == tile
                }
                _ => true,
            }
    }
}

trait FastStateLocal {
    fn scale_settled(&self, index: usize) -> bool;
}

impl FastStateLocal for State {
    fn scale_settled(&self, index: usize) -> bool {
        let decoration = self.target_scale(index);
        let surface = &self.surfaces[index];

        let scale = if surface.x.client.is_some() {
            self.xscale()
        } else {
            decoration
        };

        surface.decoration.scale == decoration && surface.scale == scale
    }
}

/// Nothing staged on the surface itself that the full path would apply, and no role
/// whose commit does more than the generic path (cursor, drag icon, input popup).
fn quiet(surface: &Surface) -> bool {
    surface.mapped
        && surface.has_role()
        && !surface.drag.role
        && !surface.captured
        && surface.popups.input_method.is_none()
        && surface.held.is_none()
        && surface.staged.buffer.is_preserved()
        && surface.damage.is_empty()
        && surface.dma.idle()
        && surface.frames.presentation.idle()
        && surface.frames.timing.idle()
        && {
            let limits = surface.next_limits();
            surface.window.limits.min == limits.min && surface.window.limits.max == limits.max
        }
        && (surface.layer_shell.role.is_none()
            || surface.layer_shell.layout == surface.layer_shell.pending_layout)
}
