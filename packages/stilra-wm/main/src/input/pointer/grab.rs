//! Ordinary client pointer grabs and cancellation of their pending releases.
use crate::input::pointer::PointerEventState as _;
use crate::input::pointer::PointerEventStateApi as _;
use crate::input::pointer::coalesce::CoalesceState as _;
use crate::input::pointer::coalesce::CoalesceStateParent as _;
use crate::render::overview::OverviewState as _;
use crate::state::Surface;
use crate::state::contracts::SeatCursorShapeState as _;
use crate::state::contracts::SeatInputLockState as _;
use crate::{render::overview::input::OverviewInputState as _, state::State};
use stilra_trace::profile::Span;
use wayland_server::Resource;
use wm_focus::hit::PointerHitStateParent as _;

pub(crate) trait PointerGrabState {
    fn pointer_leave(&mut self);
    /// An overview opened during the grab takes the pointer once it ends.
    fn overview_resume_pointer(&mut self);

    /// The slot remains valid until a surface is removed or stacking changes.
    fn cleanup_pointer_grab(&mut self) -> Option<usize>;

    /// Gives the pointer to what is under it now, unless a button or a drag holds it.
    fn reroute_idle_pointer(&mut self);

    /// Delivers enter/motion to the surface under the pointer and returns
    /// the window it belongs to, if it is a focusable one.
    fn route_pointer(&mut self, time: u32, send_motion: bool, source: Option<u64>) -> Option<u32>;
}

impl PointerGrabState for State {
    fn pointer_leave(&mut self) {
        self.finish_surface_motion();
        self.seat.pointer_focus.grab.cancel();

        if let Some(old) = &self.pointer.hover.over
            && old.is_alive()
        {
            for pointer in self.pointer_targets() {
                pointer.leave(self.serial, old);
                self.finish_pointer_frame(pointer);
            }
        }

        self.pointer.hover.over = None;
        self.seat.handlers.wheel_remainders.fill([0; 2]);
        self.input_lock_pointer_left();
        self.set_cursor_shape(wm_input::cursor::DEFAULT);
    }

    fn overview_resume_pointer(&mut self) {
        if self.resume_overview_session() {
            self.pointer_leave();
            self.overview_pointer();
            self.refresh_overview(false);
        }
    }

    fn cleanup_pointer_grab(&mut self) -> Option<usize> {
        let target = self.seat.pointer_focus.grab.target()?;
        if target.is_alive()
            && let Some(index) = self
                .surfaces
                .iter()
                .position(|s| s.obj == *target && s.rect.is_some())
        {
            return Some(index);
        }
        self.pointer_leave();
        None
    }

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

    fn reroute_idle_pointer(&mut self) {
        if self.seat.pointer_focus.buttons_held == 0
            && self.drag.is_none()
            && self.selection.drag_drop.is_none()
        {
            self.route_pointer(0, false, None);
        }
    }
}

pub(super) trait PointerGrabStateParent {
    fn record_pointer_press(&mut self, button: u32);

    fn finish_pointer_button(&mut self, time: u32, down: bool);
}

impl PointerGrabStateParent for State {
    fn record_pointer_press(&mut self, button: u32) {
        if self.pointer_targets().next().is_some()
            && let Some(target) = self.pointer.hover.over.clone()
        {
            self.seat.pointer_focus.grab.press(&target, button);
        }
    }

    fn finish_pointer_button(&mut self, time: u32, down: bool) {
        if !down && self.drag.is_none() {
            self.overview_resume_pointer();
            self.route_pointer(time, false, None);
        }
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn grab_lookup_returns_the_valid_slot_and_cancels_hidden_targets() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let target = state.surfaces[1].obj.clone();
    state.surfaces[1].rect = Some(wm_core::layout::Rect::new(0, 0, 1, 1));
    state.seat.pointer_focus.grab.press(&target, 272);
    assert_eq!(state.cleanup_pointer_grab(), Some(1));
    state.surfaces[1].rect = None;
    assert_eq!(state.cleanup_pointer_grab(), None);
    assert!(state.seat.pointer_focus.grab.target().is_none());
}
