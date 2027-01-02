//! Focus indicator visibility: a pure state machine plus its wm wiring.
//!
//! The indicator is shown briefly after a keyboard- or pointer-driven focus
//! change to a different window and while the WM modifier is held. It hides
//! while only one focusable area exists. The machine owns a single
//! deadline, so an idle desktop has no timer.

use stilra_sys::event::Timer;
use stilra_sys::time::monotonic_ns;
use wm_settings::config::{FocusIndicator, IndicatorStyle};
use wm_state::State;

pub use wm_state::anim::indicator::{Cause, TOKEN};

/// Animation indicator behaviour of the compositor.
pub trait AnimationIndicatorState {
    /// Called by arrange with the focus it settled on. Returns whether the
    /// indicator's visibility changed, so surfaces must retarget.
    fn indicator_arranged(&mut self, focused: Option<u32>) -> bool;
    /// Reflects machine state: arms the hold timer lazily and reports a
    /// visibility change.
    fn indicator_sync(&mut self) -> bool;
    /// The hold timer fired. The caller arranges when this returns `true`, as for
    /// the other two below.
    #[must_use]
    fn indicator_expired(&mut self) -> bool;
    #[must_use]
    fn indicator_held(&mut self, depressed: u32) -> bool;
    /// Applies configuration at startup and on reload.
    #[must_use]
    fn indicator_configured(&mut self, config: FocusIndicator) -> bool;
    /// Records the arranged focus and returns what surfaces draw: whether the
    /// indicator is visible and whether its style is the top-center handle.
    fn indicator_marks(&mut self, focused: Option<u32>) -> (bool, bool);
    /// Whether the indicator marks the focused window.
    fn indicator_visible(&self) -> bool;
    /// Focuses `id` as a pointer-driven change; it shows the indicator like a key.
    fn pointer_focus(&mut self, id: u32);
    /// Clears the cause once the action that set it finished.
    fn focus_by_other(&mut self);
    /// Marks the next focus change as pointer-driven (panel click, swipe).
    fn focus_by_pointer(&mut self);
    /// Marks the next focus change as keyboard-driven.
    fn focus_by_keyboard(&mut self);
}

impl AnimationIndicatorState for State {
    #[inline]
    fn indicator_arranged(&mut self, focused: Option<u32>) -> bool {
        let areas = self
            .model
            .workspace_on(self.model.focused_monitor())
            .map_or(0, |workspace| {
                self.model
                    .workspace_windows(workspace)
                    .filter(|&(id, _)| !self.model.minimized(id))
                    .count()
            });
        let cause = std::mem::take(&mut self.render.anim.indicator.machine.cause);

        self.render
            .anim
            .indicator
            .machine
            .arranged(monotonic_ns(), focused, areas, cause);

        self.indicator_sync()
    }

    #[inline]
    fn indicator_sync(&mut self) -> bool {
        let indicator = &mut self.render.anim.indicator;

        // PERF: lazy timer arming/disarming — only issue `timerfd_settime` when
        // a deadline exists and no timer is currently armed. If the deadline is
        // extended or cleared while armed, `expire_indicator` re-arms or stays
        // idle when the existing one-shot fires.
        let deadline = indicator.machine.deadline();

        if let Some(deadline) = deadline
            && indicator.armed.is_none()
        {
            if indicator.timer.is_none() {
                indicator.timer = Timer::registered(&self.sync.poll, TOKEN).ok();
            }

            if let Some(timer) = &indicator.timer
                && timer.set_at(deadline.max(1)).is_ok()
            {
                indicator.armed = Some(deadline);
            }
        }

        let visible = indicator.machine.visible();
        // Closing the marked window can leave no hide to sample down to zero.
        if visible && !indicator.applied && self.render.anim.fades.is_empty() {
            indicator.strength = 0.0;
        }

        std::mem::replace(&mut indicator.applied, visible) != visible
    }

    #[inline]
    fn indicator_expired(&mut self) -> bool {
        if let Some(timer) = &mut self.render.anim.indicator.timer
            && let Err(error) = timer.consume()
        {
            stilra_log::debug!("renderer", "indicator timer: {error}");
        }
        self.render.anim.indicator.armed = None;

        self.render.anim.indicator.machine.expire(monotonic_ns());

        self.indicator_sync()
    }

    #[inline]
    fn indicator_held(&mut self, depressed: u32) -> bool {
        // Virtual keyboards report the mask; real ones only press the key.
        let keys = match self.seat.binding_mod {
            1 => [42, 54],
            4 => [29, 97],
            8 => [56, 100],
            _ => [125, 126],
        };

        let held = depressed & self.seat.binding_mod != 0
            || keys.iter().any(|&key| self.seat.pressed[key]);

        if held == self.render.anim.indicator.machine.modifier_held() {
            return false;
        }

        self.render.anim.indicator.machine.modifier(held);

        self.indicator_sync()
    }

    #[inline]
    fn indicator_configured(&mut self, config: FocusIndicator) -> bool {
        let style_changed = self.render.anim.indicator.machine.config.style != config.style;
        self.render.anim.indicator.machine.configure(config);

        // Switching styles changes client geometry even if visibility is unchanged.
        if style_changed {
            self.dirty = wm_core_api::damage::Damage::full(self.w, self.h);
        }

        self.indicator_sync() || style_changed
    }

    #[inline]
    fn indicator_marks(&mut self, focused: Option<u32>) -> (bool, bool) {
        self.indicator_arranged(focused);
        let style = self.render.anim.indicator.machine.config.style;
        let handle = style == IndicatorStyle::Handle;

        (self.indicator_visible(), handle)
    }

    #[inline]
    fn indicator_visible(&self) -> bool {
        self.render.anim.indicator.applied
    }

    #[inline]
    fn pointer_focus(&mut self, id: u32) {
        self.render.anim.indicator.machine.cause = Cause::Pointer;
        self.model.focus(id);
    }

    #[inline]
    fn focus_by_other(&mut self) {
        self.render.anim.indicator.machine.cause = Cause::Other;
    }

    #[inline]
    fn focus_by_pointer(&mut self) {
        self.render.anim.indicator.machine.cause = Cause::Pointer;
    }

    #[inline]
    fn focus_by_keyboard(&mut self) {
        self.render.anim.indicator.machine.cause = Cause::Keyboard;
    }
}
