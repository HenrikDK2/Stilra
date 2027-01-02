use wm_focus::hit::PointerHitStateParent as _;
pub(crate) mod button;
pub(crate) mod coalesce;
pub(crate) mod constrain;
pub(crate) mod follow;
pub(crate) mod frame_motion;
pub(crate) mod grab;
#[cfg(feature = "unit-tests")]
mod hit_tests;
pub(crate) mod motion;
mod recorder;
pub(crate) mod space;
mod state;

use crate::state::State;
use wayland_server::{Resource, protocol::wl_pointer as server_pointer};
use wm_core::layout::Rect;
pub trait PointerEventStateApi {
    fn pointer_targets(&self) -> impl Iterator<Item = &server_pointer::WlPointer>;
}

impl PointerEventStateApi for State {
    fn pointer_targets(&self) -> impl Iterator<Item = &server_pointer::WlPointer> {
        self.seat.pointers.iter().filter(|p| {
            self.pointer
                .hover
                .over
                .as_ref()
                .is_some_and(|s| p.id().same_client_as(&s.id()))
        })
    }
}

pub(crate) trait PointerEventState {
    /// Motion and axes do not advance the Wayland serial. Mark the event only
    /// after a target received it, so held motion cannot trigger an early flush.
    fn finish_pointer_frame(&self, pointer: &server_pointer::WlPointer);

    fn drag_hit(
        &self,
        point: (f64, f64),
        excluded_root: Option<u32>,
    ) -> Option<(
        wayland_server::protocol::wl_surface::WlSurface,
        Rect,
        crate::scale::Scale,
    )>;
}

impl PointerEventState for State {
    fn finish_pointer_frame(&self, pointer: &server_pointer::WlPointer) {
        if pointer.version() >= 5 {
            pointer.frame();
        }
        self.pointer.frame_queued.set(true);
    }

    fn drag_hit(
        &self,
        point: (f64, f64),
        excluded_root: Option<u32>,
    ) -> Option<(
        wayland_server::protocol::wl_surface::WlSurface,
        Rect,
        crate::scale::Scale,
    )> {
        self.surface_at(point, excluded_root)
            .map(|s| (s.obj.clone(), s.buffer_rect(), s.scale))
    }
}

trait PointerEventStateLocal {
    fn profile_pointer_delivery(&self, button: u32, dispatch_ns: u64);
}

impl PointerEventStateLocal for State {
    fn profile_pointer_delivery(&self, button: u32, dispatch_ns: u64) {
        stilra_trace::profile::observe(false, || {
            let over = self.pointer.hover.over.as_ref()?;
            let surface = self.surfaces.iter().find(|surface| surface.obj == *over)?;
            Some((
                "pointer-delivery-surface",
                [u64::from(surface.id), u64::from(button), 0, dispatch_ns],
            ))
        });
    }
}
