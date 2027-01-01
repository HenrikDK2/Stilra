//! Focus indicator visibility: a pure state machine and its timer.

use stilra_sys::event::Timer;
use wm_settings::config::{FocusIndicator, IndicatorMode};

/// Token of the hold timer in the event loop.
pub const TOKEN: u64 = (1 << 57) + 16;

/// How long a keyboard focus change keeps the indicator visible before it fades.
pub const HOLD_NS: u64 = 1_600_000_000;

/// What moved focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cause {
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
    pub fn shows(self) -> bool {
        matches!(self, Self::Keyboard | Self::Pointer)
    }
}

#[derive(Default)]
pub struct Machine {
    pub config: FocusIndicator,
    /// Cause of the focus change the next arrange will observe.
    pub cause: Cause,
    pub modifier: bool,
    pub until: Option<u64>,
    pub focused: Option<u32>,
    pub areas: usize,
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
pub struct Indicator {
    pub machine: Machine,
    pub timer: Option<Timer>,
    /// Deadline the timer is armed for.
    pub armed: Option<u64>,
    pub applied: bool,
    /// Peak drawn mark strength for transfers, decaying during a hide.
    pub strength: f32,
}
