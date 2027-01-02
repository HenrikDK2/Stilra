//! Where pointer motion goes: constraints, drags and grabs first, then the surface under it.
use crate::input::pointer::constrain::{ConstrainMotionState as _, Motion};
use crate::input::pointer::follow::PointerFollowStateParent as _;
use crate::input::pointer::grab::PointerGrabState as _;
use crate::input::pointer::space::PointerSpaceState as _;
use crate::{
    drag::DragState as _, handlers::selection::dnd_grab::DndGrabState as _,
    render::overview::input::OverviewInputState as _, state::State,
};
use wm_idle::evaluate::IdleEvaluateState as _;

pub(crate) trait PointerMotionState {
    /// Real pointer motion: delivers it, then lets keyboard focus follow.
    fn motion(&mut self, time: u32, x: f64, y: f64);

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

    /// A layer surface mapped. An exclusive one breaks window move/resize grabs
    /// and takes the pointer even while a button is held elsewhere.
    fn layer_pointer_mapped(&mut self, exclusive: bool);
}

impl PointerMotionState for State {
    fn motion(&mut self, time: u32, x: f64, y: f64) {
        let delta = self.logical_delta(self.pointer.hover.position, (x, y));
        self.motion_with_delta(time, (x, y), delta, delta, None);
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
}
