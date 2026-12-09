//! Focus indicator visibility: a pure state machine plus its wm wiring.
//!
//! The indicator is shown briefly after a keyboard- or pointer-driven focus
//! change to a different window and while the WM modifier is held. It hides
//! while only one focusable area exists. The machine owns a single
//! deadline, so an idle desktop has no timer.

use crate::state::State;
use stilra_sys::{event::Timer, time::monotonic_ns};
use wm_core::config::{FocusIndicator, IndicatorMode, IndicatorStyle};

/// Token of the hold timer in the event loop.
pub(crate) const TOKEN: u64 = (1 << 57) + 16;

/// How long a keyboard focus change keeps the indicator visible before it fades.
const HOLD_NS: u64 = 900_000_000;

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
}

impl State {
    /// Called by arrange with the focus it settled on. Returns whether the
    /// indicator's visibility changed, so surfaces must retarget.
    pub(crate) fn indicator_arranged(&mut self, focused: Option<u32>) -> bool {
        let areas = self
            .model
            .workspace_on(self.model.focused_monitor())
            .map_or(0, |workspace| {
                self.model
                    .workspace_windows(workspace)
                    .filter(|&(id, _)| !self.model.minimized(id))
                    .count()
            });
        let cause = std::mem::take(&mut self.anim.indicator.machine.cause);

        self.anim
            .indicator
            .machine
            .arranged(monotonic_ns(), focused, areas, cause);

        self.indicator_sync()
    }

    /// Reflects machine state: arms or disarms the hold timer and reports a
    /// visibility change.
    fn indicator_sync(&mut self) -> bool {
        let indicator = &mut self.anim.indicator;

        // Touch the timer only when its deadline changes: key events sync often.
        let deadline = indicator.machine.deadline();

        if deadline != indicator.armed {
            if indicator.timer.is_none() && deadline.is_some() {
                indicator.timer = Timer::registered(&self.dma_poll, TOKEN).ok();
            }

            if let Some(timer) = &indicator.timer {
                let _ = timer.set_at(deadline.unwrap_or(0));
            }

            indicator.armed = deadline;
        }

        let visible = indicator.machine.visible();

        std::mem::replace(&mut indicator.applied, visible) != visible
    }

    /// The hold timer fired.
    pub(crate) fn expire_indicator(&mut self) {
        if let Some(timer) = &mut self.anim.indicator.timer {
            let _ = timer.consume();
        }

        self.anim.indicator.machine.expire(monotonic_ns());

        if self.indicator_sync() {
            self.arrange();
        }
    }

    /// Tracks the WM modifier from the depressed modifier mask.
    pub(crate) fn indicator_modifiers(&mut self, depressed: u32) {
        // Virtual keyboards report the mask; real ones only press the key.
        let keys = match self.binding_mod {
            1 => [42, 54],
            4 => [29, 97],
            8 => [56, 100],
            _ => [125, 126],
        };

        let held = depressed & self.binding_mod != 0 || keys.iter().any(|&key| self.pressed[key]);

        if held == self.anim.indicator.machine.modifier_held() {
            return;
        }

        self.anim.indicator.machine.modifier(held);

        if self.indicator_sync() {
            self.arrange();
        }
    }

    /// Applies configuration at startup and on reload.
    pub(crate) fn configure_indicator(&mut self, config: FocusIndicator) {
        self.anim.indicator.machine.configure(config);

        if self.indicator_sync() {
            self.arrange();
        }
    }

    /// Records the arranged focus and returns what surfaces draw: whether the
    /// indicator is visible and whether its style is the top-center handle.
    pub(crate) fn indicator_marks(&mut self, focused: Option<u32>) -> (bool, bool) {
        self.indicator_arranged(focused);
        let style = self.anim.indicator.machine.config.style;
        let handle = style == IndicatorStyle::Handle;

        (self.indicator_visible(), handle)
    }

    /// Whether the indicator marks the focused window.
    pub(crate) fn indicator_visible(&self) -> bool {
        self.anim.indicator.applied
    }

    /// Focuses `id` as a pointer-driven change; it shows the indicator like a key.
    pub(crate) fn pointer_focus(&mut self, id: u32) {
        self.anim.indicator.machine.cause = Cause::Pointer;
        self.model.focus(id);
    }

    /// Clears the cause once the action that set it finished.
    pub(crate) fn focus_by_other(&mut self) {
        self.anim.indicator.machine.cause = Cause::Other;
    }

    /// Marks the next focus change as keyboard-driven.
    pub(crate) fn focus_by_keyboard(&mut self) {
        self.anim.indicator.machine.cause = Cause::Keyboard;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = 1_000_000_000;

    fn machine(mode: IndicatorMode) -> Machine {
        let mut machine = Machine::default();
        machine.configure(FocusIndicator {
            mode,
            ..FocusIndicator::default()
        });
        machine.arranged(0, Some(1), 3, Cause::Other);

        machine
    }

    #[test]
    fn keyboard_focus_shows_then_fades() {
        let mut m = machine(IndicatorMode::ContextAware);
        assert!(!m.visible());
        m.arranged(SECOND, Some(2), 3, Cause::Keyboard);
        assert!(m.visible());
        let deadline = m.deadline().unwrap();
        m.expire(deadline - 1);
        assert!(m.visible());
        m.expire(deadline);
        assert!(!m.visible());
        assert_eq!(m.deadline(), None);
    }

    #[test]
    fn pointer_focus_shows_then_fades() {
        let mut m = machine(IndicatorMode::ContextAware);
        m.arranged(SECOND, Some(2), 3, Cause::Pointer);
        assert!(m.visible());
        m.arranged(2 * SECOND, Some(3), 3, Cause::Pointer);
        assert!(m.visible());
        assert_eq!(m.deadline(), Some(2 * SECOND + HOLD_NS));
    }

    #[test]
    fn other_causes_never_show() {
        let mut m = machine(IndicatorMode::ContextAware);
        m.arranged(SECOND, Some(2), 3, Cause::Other);
        assert!(!m.visible());
    }

    #[test]
    fn unchanged_focus_does_not_restart_the_display() {
        let mut m = machine(IndicatorMode::ContextAware);
        m.arranged(SECOND, Some(1), 3, Cause::Keyboard);
        assert!(!m.visible());
    }

    #[test]
    fn modifier_hold_keeps_it_visible_until_release() {
        let mut m = machine(IndicatorMode::ContextAware);
        m.modifier(true);
        assert!(m.visible());
        m.expire(100 * SECOND);
        assert!(m.visible());
        m.modifier(false);
        assert!(!m.visible());
    }

    #[test]
    fn single_area_hides_context_aware() {
        let mut m = machine(IndicatorMode::ContextAware);
        m.modifier(true);
        m.arranged(SECOND, Some(1), 1, Cause::Keyboard);
        assert!(!m.visible());
        m.arranged(SECOND, Some(1), 2, Cause::Other);
        assert!(m.visible());
    }

    #[test]
    fn always_ignores_context() {
        let mut m = machine(IndicatorMode::Always);
        assert!(m.visible());
        m.arranged(SECOND, Some(1), 1, Cause::Pointer);
        assert!(m.visible());
        m.arranged(SECOND, None, 0, Cause::Other);
        assert!(!m.visible());
    }

    #[test]
    fn disabled_shows_nothing() {
        let mut m = machine(IndicatorMode::Disabled);
        m.modifier(true);
        m.arranged(SECOND, Some(2), 3, Cause::Keyboard);
        assert!(!m.visible());
        assert_eq!(m.deadline(), None);
    }

    #[test]
    fn leaving_context_mode_drops_the_pending_fade() {
        let mut m = machine(IndicatorMode::ContextAware);
        m.arranged(SECOND, Some(2), 3, Cause::Keyboard);
        m.configure(FocusIndicator {
            mode: IndicatorMode::Disabled,
            ..FocusIndicator::default()
        });
        assert_eq!(m.deadline(), None);
    }
}
