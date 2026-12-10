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

use super::{State, Surface};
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

impl State {
    /// Whether committing surface `index` would apply nothing but its frame callbacks.
    pub(crate) fn callbacks_only(&self, index: usize) -> bool {
        let surface = &self.surfaces[index];

        !surface.pending_dirty
            && quiet(surface)
            && self.shm_copies.in_flight(surface.id) == 0
            && self.scale_settled(index)
            && self.tile_settled(surface)
            && self.subsurfaces_settled(&surface.obj, surface.sub.as_deref())
    }

    /// The fast path: the pending callbacks become due at the next frame.
    pub(crate) fn commit_callbacks(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        surface.committed_callbacks = surface.callbacks.len();
        crate::profile::surfaces::committed(surface, false);
    }

    /// Runs `full`, the ordinary commit of `obj`, and panics unless it left the state
    /// the fast path would have.
    pub(crate) fn verify_callbacks_only(&mut self, obj: &WlSurface, full: impl FnOnce(&mut Self)) {
        let expected = self.commit_digest(obj, true);
        full(self);
        let actual = self.commit_digest(obj, false);

        assert_eq!(
            expected, actual,
            "callback-only commit fast path diverges from the full commit"
        );
    }

    /// Observable state a commit of `obj` can change; `fast` predicts the fast path.
    fn commit_digest(&self, obj: &WlSurface, fast: bool) -> Vec<String> {
        let mut digest = vec![
            format!("dirty {:?}", self.dirty.iter().collect::<Vec<_>>()),
            format!("xwindows {}", self.x.windows_changed),
        ];

        for surface in &self.surfaces {
            let callbacks = if fast && surface.obj == *obj {
                surface.callbacks.len()
            } else {
                surface.committed_callbacks
            };

            digest.push(format!(
                "{} rect {:?} stack {} mapped {} image {}x{} alpha {} geometry {:?} window {:?} \
                 configured {:?} scale {:?} limits {:?}/{:?} buffer {} lazy {} solid {:?} \
                 callbacks {}/{} model {:?} queued {} copies {}",
                surface.id,
                surface.rect,
                surface.stack,
                surface.mapped,
                surface.image_w,
                surface.image_h,
                surface.alpha,
                surface.geometry,
                surface.window_geometry,
                surface.configured,
                surface.scale,
                surface.limits.min,
                surface.limits.max,
                surface.has_committed_buffer,
                surface.lazy,
                surface.solid_pixel,
                callbacks,
                surface.callbacks.len(),
                self.model.rect(surface.id),
                surface.dma.queue_len(),
                self.shm_copies.in_flight(surface.id),
            ));
        }

        digest
    }

    fn scale_settled(&self, index: usize) -> bool {
        let decoration = self.target_scale(index);
        let surface = &self.surfaces[index];

        let scale = if surface.x.client.is_some() {
            self.xscale()
        } else {
            decoration
        };

        surface.decoration_scale == decoration && surface.scale == scale
    }

    /// A floating tile already matches the size the client committed last.
    fn tile_settled(&self, surface: &Surface) -> bool {
        let floating = self.model.floating(surface.id);

        !floating
            || match (surface.rect, self.model.rect(surface.id)) {
                (Some(tile), Some(wanted)) => surface.tile(wanted, true, surface.border) == tile,
                _ => true,
            }
    }
}

/// Nothing staged on the surface itself that the full path would apply, and no role
/// whose commit does more than the generic path (cursor, drag icon, input popup).
fn quiet(surface: &Surface) -> bool {
    surface.mapped
        && surface.has_role()
        && !surface.drag_icon
        && !surface.captured
        && surface.ime_popup.is_none()
        && surface.held.is_none()
        && surface.pending.is_preserved()
        && surface.damage.is_empty()
        && surface.dma.idle()
        && surface.presentation.idle()
        && surface.timing.idle()
        && surface.limits.min == surface.pending_limits.min
        && surface.limits.max == surface.pending_limits.max
        && (surface.layer.is_none() || surface.layer_layout == surface.pending_layer)
}
