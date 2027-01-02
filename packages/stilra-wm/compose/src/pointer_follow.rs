//! Focus follows mouse: real pointer motion moves keyboard focus to the
//! window under the pointer. The hit test is the one `route_pointer` already
//! ran for `wl_pointer.enter`; this module only decides what to do with it.

use stilra_sys::event::Timer;
use stilra_sys::time::monotonic_ns;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::KeyboardInteractivity;
use wm_anim::indicator::AnimationIndicatorState as _;
use wm_commit_intake::cursor_surface::follow_cursor_scale;
use wm_links::contracts::ArrangeRequestState as _;
use wm_state::State;
use wm_window::outputs::output_at;

/// Poll token of the hover-focus dwell timer.
pub const FOCUS_DWELL_TOKEN: u64 = (1 << 57) + 21;

/// Hover dwell before focus-follows-mouse switches windows (~28 ms).
/// Flushed immediately before any button press, scroll, or key press.
const FOCUS_DWELL_NS: u64 = 28_000_000;

pub trait PointerFollowState {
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
        if let Some(timer) = &mut self.pointer.motion.hover_focus.timer
            && let Err(error) = timer.consume()
        {
            stilra_log::debug!("input", "hover focus timer: {error}");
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

pub trait PointerFollowStateParent {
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
        self.trace.push(wm_trace_model::Event::Text(text.into()));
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
