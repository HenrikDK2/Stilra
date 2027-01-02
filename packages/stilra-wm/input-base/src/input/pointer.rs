use wm_focus::hit::PointerHitStateParent as _;
pub mod coalesce;
pub mod constrain;
pub mod frame_motion;
pub mod grab;
pub mod space;

use wayland_server::{Resource, protocol::wl_pointer as server_pointer};
use wm_core_api::layout::Rect;
use wm_state::State;
pub trait PointerEventStateApi {
    fn pointer_targets(&self) -> impl Iterator<Item = &server_pointer::WlPointer>;
}

impl PointerEventStateApi for State {
    #[inline]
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

pub trait PointerEventState {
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
        wm_output::scale::Scale,
    )>;
}

impl PointerEventState for State {
    #[inline]
    fn finish_pointer_frame(&self, pointer: &server_pointer::WlPointer) {
        if pointer.version() >= 5 {
            pointer.frame();
        }
        self.pointer.frame_queued.set(true);
    }

    #[inline]
    fn drag_hit(
        &self,
        point: (f64, f64),
        excluded_root: Option<u32>,
    ) -> Option<(
        wayland_server::protocol::wl_surface::WlSurface,
        Rect,
        wm_output::scale::Scale,
    )> {
        self.surface_at(point, excluded_root)
            .map(|s| (s.obj.clone(), s.buffer_rect(), s.scale))
    }
}

pub trait PointerEventStateLocal {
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
