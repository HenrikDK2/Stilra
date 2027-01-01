//! Focus indicator visibility: a pure state machine plus its wm wiring.
//!
//! The indicator is shown briefly after a keyboard- or pointer-driven focus
//! change to a different window and while the WM modifier is held. It hides
//! while only one focusable area exists. The machine owns a single
//! deadline, so an idle desktop has no timer.

use crate::state::State;
use crate::window_management::arrange::ArrangeState as _;
use stilra_sys::event::Timer;
use stilra_sys::time::monotonic_ns;
use wm_core::config::{FocusIndicator, IndicatorMode, IndicatorStyle};

/// Token of the hold timer in the event loop.
pub(crate) const TOKEN: u64 = (1 << 57) + 16;

/// How long a keyboard focus change keeps the indicator visible before it fades.
const HOLD_NS: u64 = 1_600_000_000;

/// What moved focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Cause {
    /// Opening, closing, activation requests and other non-input changes.
    #[default]
    Other,
    /// A key binding: focus direction, workspace keys, window cycling.
    Keyboard,
    /// Click, touch or focus-follows-mouse.
    Pointer,
}

impl Cause {
    /// Whether a focus change from this cause shows the indicator.
    fn shows(self) -> bool {
        matches!(self, Self::Keyboard | Self::Pointer)
    }
}

#[derive(Default)]
pub(crate) struct Machine {
    pub config: FocusIndicator,
    /// Cause of the focus change the next arrange will observe.
    pub cause: Cause,
    modifier: bool,
    until: Option<u64>,
    focused: Option<u32>,
    areas: usize,
}

impl Machine {
    /// Whether the focused window shows the indicator now.
    pub fn visible(&self) -> bool {
        if self.focused.is_none() {
            return false;
        }

        match self.config.mode {
            IndicatorMode::Disabled => false,
            IndicatorMode::Always => true,
            IndicatorMode::ContextAware => {
                self.areas > 1 && (self.modifier || self.until.is_some())
            }
        }
    }

    /// Records the arranged focus. `cause` is what moved it.
    pub fn arranged(&mut self, now: u64, focused: Option<u32>, areas: usize, cause: Cause) {
        if focused != self.focused
            && cause.shows()
            && self.config.mode == IndicatorMode::ContextAware
        {
            self.until = Some(now.saturating_add(HOLD_NS));
        }

        self.focused = focused;
        self.areas = areas;
    }

    /// The WM modifier went down or up.
    pub fn modifier_held(&self) -> bool {
        self.modifier
    }

    pub fn modifier(&mut self, held: bool) {
        self.modifier = held;
    }

    /// Ends the brief display once its deadline passed.
    pub fn expire(&mut self, now: u64) {
        if self.until.is_some_and(|until| now >= until) {
            self.until = None;
        }
    }

    /// When the brief display ends, if one is running.
    pub fn deadline(&self) -> Option<u64> {
        self.until
    }

    pub fn configure(&mut self, config: FocusIndicator) {
        self.config = config;

        if config.mode != IndicatorMode::ContextAware {
            self.until = None;
        }
    }
}

/// The wm side: the machine, its hold timer and the last applied visibility.
#[derive(Default)]
pub(crate) struct Indicator {
    pub machine: Machine,
    timer: Option<Timer>,
    /// Deadline the timer is armed for.
    armed: Option<u64>,
    applied: bool,
    /// Peak drawn mark strength for transfers, decaying during a hide.
    pub(super) strength: f32,
}

/// Animation indicator behaviour of the compositor.
pub(crate) trait AnimationIndicatorState {
    /// Called by arrange with the focus it settled on. Returns whether the
    /// indicator's visibility changed, so surfaces must retarget.
    fn indicator_arranged(&mut self, focused: Option<u32>) -> bool;
    /// Reflects machine state: arms the hold timer lazily and reports a
    /// visibility change.
    fn indicator_sync(&mut self) -> bool;
    /// The hold timer fired.
    fn expire_indicator(&mut self);
    /// Tracks the WM modifier from the depressed modifier mask.
    fn indicator_modifiers(&mut self, depressed: u32);
    /// Applies configuration at startup and on reload.
    fn configure_indicator(&mut self, config: FocusIndicator);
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

    fn expire_indicator(&mut self) {
        if let Some(timer) = &mut self.render.anim.indicator.timer {
            let _ = timer.consume();
        }
        self.render.anim.indicator.armed = None;

        self.render.anim.indicator.machine.expire(monotonic_ns());

        if self.indicator_sync() {
            self.arrange();
        }
    }

    fn indicator_modifiers(&mut self, depressed: u32) {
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
            return;
        }

        self.render.anim.indicator.machine.modifier(held);

        if self.indicator_sync() {
            self.arrange();
        }
    }

    fn configure_indicator(&mut self, config: FocusIndicator) {
        let style_changed = self.render.anim.indicator.machine.config.style != config.style;
        self.render.anim.indicator.machine.configure(config);

        // Switching styles changes client geometry even if visibility is unchanged.
        if style_changed {
            self.dirty = crate::render::Damage::full(self.w, self.h);
        }

        if self.indicator_sync() || style_changed {
            self.arrange();
        }
    }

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
