//! Ordinary client pointer grabs and cancellation of their pending releases.
use crate::render::overview::input::OverviewInputState as _;
use crate::state::State;
use wayland_server::Resource;

impl State {
    pub(crate) fn pointer_leave(&mut self) {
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

    /// The slot remains valid until a surface is removed or stacking changes.
    pub(crate) fn cleanup_pointer_grab(&mut self) -> Option<usize> {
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

    pub(super) fn record_pointer_press(&mut self, button: u32) {
        if self.pointer_targets().next().is_some()
            && let Some(target) = self.pointer.hover.over.clone()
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
