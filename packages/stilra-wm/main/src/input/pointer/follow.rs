//! Focus follows mouse: real pointer motion moves keyboard focus to the
//! window under the pointer. The hit test is the one `route_pointer` already
//! ran for `wl_pointer.enter`; this module only decides what to do with it.

use crate::commit::cursor_surface::follow_cursor_scale;
use crate::output::outputs::output_at;
use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::state::State;
use crate::state::contracts::ArrangeRequestState as _;
use stilra_sys::event::Timer;
use stilra_sys::time::monotonic_ns;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::KeyboardInteractivity;

/// Poll token of the hover-focus dwell timer.
pub(crate) const FOCUS_DWELL_TOKEN: u64 = (1 << 57) + 21;

/// Hover dwell before focus-follows-mouse switches windows (~28 ms).
/// Flushed immediately before any button press, scroll, or key press.
const FOCUS_DWELL_NS: u64 = 28_000_000;

pub(crate) trait PointerFollowState {
    /// The hover-focus dwell timer fired.
    fn hover_focus_timer_fired(&mut self);

    /// Immediately applies any pending debounced hover-focus target.
    /// Must be called before any pointer button press, scroll, or key press so
    /// clicks and typing never misroute to the previously focused window.
    fn flush_hover_focus(&mut self);

    /// Focus must stay put during drags and held buttons, under a popup grab
    /// and while an exclusive-keyboard layer surface (launcher, lock) is up.
    fn focus_locked(&self) -> bool;
}

impl PointerFollowState for State {
    fn hover_focus_timer_fired(&mut self) {
        if let Some(timer) = &mut self.pointer.motion.hover_focus.timer {
            let _ = timer.consume();
        }
        self.pointer.motion.hover_focus.armed = false;

        let Some(id) = self.pointer.motion.hover_focus.pending else {
            return;
        };

        let now = monotonic_ns();
        let deadline = self.pointer.motion.hover_focus.deadline_ns;
        if now < deadline
            && let Some(timer) = &self.pointer.motion.hover_focus.timer
            && timer.set_at(deadline.max(1)).is_ok()
        {
            self.pointer.motion.hover_focus.armed = true;
            return;
        }

        stilra_sys::event::note_work();
        self.pointer.motion.hover_focus.pending = None;
        self.apply_hover_focus(id);
    }

    fn flush_hover_focus(&mut self) {
        let Some(id) = self.pointer.motion.hover_focus.pending.take() else {
            return;
        };

        self.apply_hover_focus(id);
    }

    fn focus_locked(&self) -> bool {
        if self.seat.pointer_focus.buttons_held > 0 || self.drag.is_some() {
            return true;
        }

        self.surfaces.iter().any(|s| {
            let exclusive_layer = s.mapped
                && s.layer_shell.role.is_some()
                && s.layer_shell.layout.keyboard == KeyboardInteractivity::Exclusive;
            let popup_grab = s.rect.is_some()
                && s.popups
                    .xdg
                    .as_ref()
                    .is_some_and(|p| p.grabbed && !p.dismissed);

            exclusive_layer || popup_grab
        })
    }
}

pub(super) trait PointerFollowStateParent {
    /// Called on every real motion event with the window under the pointer.
    /// Coalesces rapid sweeps across windows behind a ~28 ms dwell timer so
    /// fast sweeps do not trigger focus storms or break cursor-plane-only flips.
    fn focus_hovered(&mut self, hovered: Option<u32>);

    /// Moves keyboard focus to the output under the pointer once it crossed
    /// onto another one. A single output returns at once.
    fn follow_output(&mut self, position: (f64, f64));
}

impl PointerFollowStateParent for State {
    fn focus_hovered(&mut self, hovered: Option<u32>) {
        if !self.seat.pointer_focus.follows_mouse {
            self.pointer.motion.hover_focus.pending = None;
            return;
        }

        let Some(id) = hovered else {
            self.pointer.motion.hover_focus.pending = None;
            return;
        };

        if self.model.current() == Some(id) || self.focus_locked() {
            self.pointer.motion.hover_focus.pending = None;
            return;
        }

        // PERF: debounce hover-focus switches (~28 ms dwell) with lazy timer
        // re-arming so rapid mouse sweeps between windows avoid focus storms,
        // `arrange_windows()` churn, and `scene-dirty` cursor-plane refusals.
        // Measure residence in a window, not stillness. A high-rate mouse
        // otherwise postpones activation indefinitely, even past a due wake.
        if self.pointer.motion.hover_focus.pending == Some(id) {
            return;
        }
        let deadline = monotonic_ns().saturating_add(FOCUS_DWELL_NS);
        let debounce = &mut self.pointer.motion.hover_focus;
        debounce.pending = Some(id);
        debounce.deadline_ns = deadline;

        if !debounce.armed {
            if debounce.timer.is_none() {
                debounce.timer = Timer::registered(&self.sync.poll, FOCUS_DWELL_TOKEN).ok();
            }

            if let Some(timer) = &debounce.timer {
                if timer.set_at(deadline.max(1)).is_ok() {
                    debounce.armed = true;
                } else {
                    self.flush_hover_focus();
                }
            } else {
                self.flush_hover_focus();
            }
        }
    }

    fn follow_output(&mut self, position: (f64, f64)) {
        if self.outputs.len() < 2 {
            return;
        }

        // Cursor images follow the scale of the output under the pointer.
        follow_cursor_scale(self);

        let index = output_at(self, position);

        if !self.seat.pointer_focus.follows_mouse
            || index == self.model.focused_monitor()
            || self.focus_locked()
        {
            return;
        }

        if !self.session.lock.locked() {
            self.focus_by_pointer();
        }
        self.model.focus_monitor(index);
        let text = format!("output-focus {}", self.outputs[index].name);
        self.trace.push(crate::trace::Event::Text(text.into()));
        self.request_arrange();
    }
}

trait PointerFollowStateLocal {
    fn apply_hover_focus(&mut self, id: u32);
}

impl PointerFollowStateLocal for State {
    fn apply_hover_focus(&mut self, id: u32) {
        if !self.seat.pointer_focus.follows_mouse
            || self.model.current() == Some(id)
            || self.focus_locked()
        {
            return;
        }

        if !self.surfaces.iter().any(|s| s.id == id && s.mapped) {
            return;
        }

        let old = self.model.current();
        self.pointer_focus(id);
        // PERF: use lightweight focus-only update when window geometry did not change.
        if !self.request_focus_arrange(old, id) {
            self.request_arrange();
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::input::ownership::OwnershipState as _;
    use crate::input::pointer::follow::{PointerFollowState as _, PointerFollowStateParent as _};
    use crate::output::outputs::add_outputs;
    use crate::state::contracts::ArrangeRequestState as _;
    use crate::window_management::arrange::hooks::tests::{calls, recorded};

    use crate::output::output_size::sync_output_monitors;

    use crate::output::outputs::output_at;

    #[stilra_unit::test]
    fn leaving_windows_clears_an_armed_hover_before_a_flush() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        state.seat.pointer_focus.follows_mouse = true;
        let id = state.surfaces[0].id;
        state.focus_hovered(Some(id));
        assert_eq!(state.pointer.motion.hover_focus.pending, Some(id));
        state.focus_hovered(None);
        assert!(state.pointer.motion.hover_focus.pending.is_none());
    }

    #[stilra_unit::test]
    fn crossing_outputs_respects_focus_policy_and_button_grab() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        add_outputs(&mut state, 1);
        state.outputs[1].canvas.x = state.outputs[0].canvas.w;
        sync_output_monitors(&mut state);
        let position = (state.outputs[1].canvas.x as f64 + 1.0, 1.0);
        state.pointer.hover.position = position;
        assert_eq!(output_at(&state, position), 1);
        state.seat.pointer_focus.follows_mouse = false;
        state.follow_output(position);
        assert_eq!(state.model.focused_monitor(), 0);
        state.seat.pointer_focus.follows_mouse = true;
        state.seat.pointer_focus.buttons_held = 1;
        state.follow_output(position);
        assert_eq!(state.model.focused_monitor(), 0);
        state.seat.pointer_focus.buttons_held = 0;
        state.follow_output(position);
        assert_eq!(state.model.focused_monitor(), 1);
    }

    #[stilra_unit::test]
    fn motion_inside_a_pending_target_does_not_restart_the_dwell() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        state.seat.pointer_focus.follows_mouse = true;
        let [a, b] = [state.surfaces[0].id, state.surfaces[1].id];
        for id in [a, b] {
            state.model.insert_with_geometry(id, None, None);
        }
        state.surfaces[1].mapped = true;
        state.model.focus(a);
        state.focus_hovered(Some(b));
        // A final sample arrived in the same dispatch as the due timer.
        state.pointer.motion.hover_focus.deadline_ns = 0;
        state.focus_hovered(Some(b));
        state.hover_focus_timer_fired();
        assert_eq!(state.model.current(), Some(b));
        assert!(state.pointer.motion.hover_focus.pending.is_none());
        assert!(!state.pointer.motion.hover_focus.armed);
    }

    #[stilra_unit::test]
    fn hover_focus_debounces_sweeps_and_flushes_immediately_on_input() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let a = state.surfaces[0].id;
        let b = state.surfaces[1].id;
        state.surfaces[0].mapped = true;
        state.surfaces[1].mapped = true;
        state.model.insert_with_geometry(a, None, None);
        state.model.insert_with_geometry(b, None, None);
        state.model.focus(a);
        state.request_arrange();
        state.dirty.clear();
        state.seat.pointer_focus.follows_mouse = true;

        // Rapid sweep onto B and back to A before dwell expires leaves focus on A
        // and does not dirty the scene (cursor-plane-only remains eligible).
        state.focus_hovered(Some(b));
        assert_eq!(state.model.current(), Some(a));
        assert_eq!(state.pointer.motion.hover_focus.pending, Some(b));
        assert!(state.dirty.is_empty());

        state.focus_hovered(Some(a));
        assert_eq!(state.model.current(), Some(a));
        assert_eq!(state.pointer.motion.hover_focus.pending, None);
        assert!(state.dirty.is_empty());

        // Hovering B and immediately flushing (as on click/key/scroll) switches focus to B.
        state.focus_hovered(Some(b));
        assert_eq!(state.model.current(), Some(a));
        state.flush_hover_focus();
        assert_eq!(state.model.current(), Some(b));
        assert_eq!(state.pointer.motion.hover_focus.pending, None);

        // Routed pointer button press also flushes pending hover-focus immediately.
        state.focus_hovered(Some(a));
        assert_eq!(state.model.current(), Some(b));
        state.source_button(
            (
                1,
                272,
                wayland_server::protocol::wl_pointer::ButtonState::Pressed,
            ),
            crate::input::ownership::Source::Routed(0),
            None,
        );
        assert_eq!(state.model.current(), Some(a));
        assert_eq!(state.pointer.motion.hover_focus.pending, None);

        // When old focus is floating, arrange_focus_only must bail out to full arrange().
        state
            .model
            .set_float(a, true, wm_core::layout::Rect::new(10, 10, 200, 200));
        state.request_arrange();
        assert!(!state.request_focus_arrange(Some(a), b));
    }

    #[stilra_unit::test]
    fn output_focus_change_arranges() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        add_outputs(&mut state, 1);
        state.outputs[1].canvas.x = state.outputs[0].canvas.w;
        sync_output_monitors(&mut state);
        state.seat.pointer_focus.follows_mouse = true;
        recorded(&mut state);

        state.follow_output((state.outputs[1].canvas.x as f64 + 1.0, 1.0));

        assert_eq!(calls(), ["full"]);
    }

    #[stilra_unit::test]
    fn hover_focus_change_tries_the_focus_update_then_arranges() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let [a, b] = [state.surfaces[0].id, state.surfaces[1].id];

        for (surface, id) in [a, b].into_iter().enumerate() {
            state.surfaces[surface].mapped = true;
            state.model.insert_with_geometry(id, None, None);
        }

        state.model.focus(a);
        state.seat.pointer_focus.follows_mouse = true;
        recorded(&mut state);

        state.focus_hovered(Some(b));
        state.flush_hover_focus();

        assert_eq!(calls(), ["focus", "full"]);
    }
}
