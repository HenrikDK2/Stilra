//! Ordinary client pointer grabs and cancellation of their pending releases.
use crate::state::{State, Surface};
use wayland_server::Resource;

impl State {
    pub(crate) fn pointer_leave(&mut self) {
        self.finish_surface_motion();
        self.seat.pointer_focus.grab.cancel();

        if let Some(old) = &self.hover.over
            && old.is_alive()
        {
            for pointer in self.pointer_targets() {
                pointer.leave(self.serial, old);
                self.finish_pointer_frame(pointer);
            }
        }

        self.hover.over = None;
        self.seat.handlers.wheel_remainders.fill([0; 2]);
        self.input_lock_pointer_left();
        self.set_cursor_shape(crate::handlers::cursor_shape::DEFAULT);
    }

    pub(crate) fn cleanup_pointer_grab(&mut self) {
        let invalid = self.seat.pointer_focus.grab.target().is_some_and(|target| {
            !target.is_alive()
                || !self
                    .surfaces
                    .iter()
                    .any(|surface| surface.obj == *target && surface.rect.is_some())
        });
        if invalid {
            self.pointer_leave();
        }
    }

    pub(super) fn grabbed_pointer_surface(&self) -> Option<&Surface> {
        let target = self.seat.pointer_focus.grab.target()?;
        self.surfaces.iter().find(|surface| surface.obj == *target)
    }

    pub(super) fn record_pointer_press(&mut self, button: u32) {
        if self.pointer_targets().next().is_some()
            && let Some(target) = self.hover.over.clone()
        {
            self.seat.pointer_focus.grab.press(&target, button);
        }
    }

    pub(super) fn finish_pointer_button(&mut self, time: u32, down: bool) {
        if !down && self.drag.is_none() {
            self.overview_resume_pointer();
            self.route_pointer(time, false, None);
        }
    }
}
