use crate::handlers::input_lock::SeatInputLockState as _;
use crate::input::pointer::coalesce::CoalesceState as _;
use crate::input::pointer::follow::PointerFollowStateParent as _;
use crate::input::pointer::follow::PointerFollowSurface as _;
use crate::input::pointer::grab::PointerGrabState as _;
use crate::input::pointer::hit::PointerHitStateParent as _;
use crate::input::pointer::space::PointerSpaceState as _;
use crate::{
    drag::DragState as _, handlers::selection::dnd_grab::DndGrabState as _,
    render::overview::input::OverviewInputState as _,
    session::idle::evaluate::IdleEvaluateState as _,
};
pub(crate) mod coalesce;
pub(crate) use coalesce::TOKEN as MOTION;
pub(crate) mod follow;
pub(crate) use follow::FOCUS_DWELL_TOKEN as FOCUS_DWELL;
pub(crate) mod button;
pub(crate) mod frame_motion;
pub(crate) mod grab;
pub(crate) mod hit;
mod recorder;
pub(crate) mod space;
mod state;
pub(crate) use state::PointerState;

use crate::{
    handlers::input_lock::Motion,
    state::{State, Surface},
};
use stilra_trace::profile::Span;
use wayland_server::{Resource, protocol::wl_pointer as server_pointer};
use wm_core::layout::Rect;
pub trait PointerEventStateApi {
    fn pointer_targets(&self) -> impl Iterator<Item = &server_pointer::WlPointer>;

    /// Real pointer motion: delivers it, then lets keyboard focus follow.
    fn motion(&mut self, time: u32, x: f64, y: f64);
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

    fn motion(&mut self, time: u32, x: f64, y: f64) {
        let delta = self.logical_delta(self.pointer.hover.position, (x, y));
        self.motion_with_delta(time, (x, y), delta, delta, None);
    }
}

pub(crate) trait PointerEventState {
    /// A layer surface mapped. An exclusive one breaks window move/resize grabs
    /// and takes the pointer even while a button is held elsewhere.
    fn layer_pointer_mapped(&mut self, exclusive: bool);

    /// Motion and axes do not advance the Wayland serial. Mark the event only
    /// after a target received it, so held motion cannot trigger an early flush.
    fn finish_pointer_frame(&self, pointer: &server_pointer::WlPointer);

    fn motion_with_delta(
        &mut self,
        time: u32,
        position: (f64, f64),
        delta: (f64, f64),
        unaccelerated: (f64, f64),
        source: Option<u64>,
    );

    /// Re-routes the pointer to a synthetic position: no focus decision.
    fn repoint(&mut self, time: u32, x: f64, y: f64);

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
    fn layer_pointer_mapped(&mut self, exclusive: bool) {
        if exclusive && let Some(drag) = self.drag {
            self.cancel_window_drag(drag.id);
        }

        let idle = self.seat.pointer_focus.buttons_held == 0
            && self.drag.is_none()
            && self.selection.drag_drop.is_none();

        if idle || exclusive && self.selection.drag_drop.is_none() {
            if exclusive {
                self.seat.pointer_focus.grab.cancel();
            }
            self.route_pointer(0, false, None);
        }
    }

    fn finish_pointer_frame(&self, pointer: &server_pointer::WlPointer) {
        if pointer.version() >= 5 {
            pointer.frame();
        }
        self.pointer.frame_queued.set(true);
    }

    fn motion_with_delta(
        &mut self,
        time: u32,
        position: (f64, f64),
        delta: (f64, f64),
        unaccelerated: (f64, f64),
        source: Option<u64>,
    ) {
        // Every pointer source (evdev, virtual pointer, fixtures) lands here; the report keys
        // pointer-motion intervals off it.
        stilra_trace::profile::instant!(
            "pointer-motion",
            [stilra_sys::time::monotonic_ns(), 0, 0, 0]
        );
        let _cpu = crate::profile::motion::MotionCpu::start();
        self.note_input();

        let Motion::To(x, y) = self.constrain_motion(time, position, delta, unaccelerated) else {
            return;
        };

        self.pointer.hover.position = (x, y);

        if self.update_pointer_dnd(time) {
            return;
        }

        if self.drag_motion(x as i32, y as i32) || self.overview_pointer() {
            return;
        }

        self.follow_output((x, y));
        let hovered = self.route_pointer(time, true, source);
        self.focus_hovered(hovered);
    }

    fn repoint(&mut self, time: u32, x: f64, y: f64) {
        self.pointer.hover.position = (x, y);

        if !self.update_pointer_dnd(time) && !self.drag_motion(x as i32, y as i32) {
            self.route_pointer(time, true, None);
        }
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
    /// Delivers enter/motion to the surface under the pointer and returns
    /// the window it belongs to, if it is a focusable one.
    fn route_pointer(&mut self, time: u32, send_motion: bool, source: Option<u64>) -> Option<u32>;

    fn profile_pointer_delivery(&self, button: u32, dispatch_ns: u64);
}

impl PointerEventStateLocal for State {
    fn route_pointer(&mut self, time: u32, send_motion: bool, source: Option<u64>) -> Option<u32> {
        let grabbed = self.cleanup_pointer_grab();
        if self.overview_pointer() {
            return None;
        }

        let dispatch = stilra_trace::profile::span!(
            "pointer-dispatch",
            [
                u64::from(time),
                u64::from(send_motion),
                0,
                source.unwrap_or(0)
            ]
        );
        let (x, y) = self.pointer.hover.position;
        let hit = grabbed
            .map(|index| &self.surfaces[index])
            .or_else(|| self.surface_at((x, y), None));
        let same = self.pointer.hover.over.as_ref() == hit.map(|s| &s.obj);
        let window = hit.and_then(Surface::focusable_window);

        if !same {
            let target = hit.map(|s| (s.obj.clone(), s.buffer_rect(), s.scale));
            self.pointer_leave();

            if let Some((obj, r, scale)) = target {
                self.pointer.hover.over = Some(obj.clone());

                let (local_x, local_y) = scale.local_point((x, y), (r.x, r.y));

                for p in self.pointer_targets() {
                    p.enter(self.serial, &obj, local_x, local_y);

                    self.finish_pointer_frame(p);
                }
            }
        } else if send_motion && let Some(s) = hit {
            let rect = s.buffer_rect();
            let local = s.scale.local_point((x, y), (rect.x, rect.y));
            let dispatch_ns = dispatch.as_ref().map_or(0, Span::timestamp_ns);
            self.deliver_hovered_motion(time, local, dispatch_ns);
        }

        window
    }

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
