//! Keyboard state a client receives besides the keymap.

use std::time::Duration;

/// Masks and group from `wl_keyboard.modifiers`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModifierState {
    pub depressed: u32,
    pub latched: u32,
    pub locked: u32,

    /// Effective layout index (the event's `group` argument).
    pub group: u32,
}

impl ModifierState {
    /// Modifiers in effect: depressed, latched or locked.
    pub fn effective(&self) -> u32 {
        self.depressed | self.latched | self.locked
    }
}

/// Modifiers clients test for shortcuts and text input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modifier {
    Shift,
    CapsLock,
    Control,
    Alt,

    /// Super / Windows key.
    Logo,

    NumLock,

    /// AltGr on most European layouts.
    LevelThree,
}

impl Modifier {
    pub(crate) const COUNT: usize = 7;

    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::Shift,
        Self::CapsLock,
        Self::Control,
        Self::Alt,
        Self::Logo,
        Self::NumLock,
        Self::LevelThree,
    ];

    /// Virtual modifier name that defines the mask, and the real modifier
    /// index used when the keymap does not declare it.
    pub(crate) fn source(self) -> (&'static str, usize) {
        match self {
            Self::Shift => ("Shift", 0),
            Self::CapsLock => ("Lock", 1),
            Self::Control => ("Control", 2),
            Self::Alt => ("Alt", 3),
            Self::NumLock => ("NumLock", 4),
            Self::Logo => ("Super", 6),
            Self::LevelThree => ("LevelThree", 7),
        }
    }
}

/// Values from `wl_keyboard.repeat_info`, passed through unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepeatInfo {
    /// Characters per second; 0 disables repeat.
    pub rate: i32,

    /// Milliseconds before the first repeat.
    pub delay: i32,
}

impl Default for RepeatInfo {
    /// Before the event arrives, wl_keyboard version < 4 clients use 25 Hz after 600 ms.
    fn default() -> Self {
        Self {
            rate: 25,
            delay: 600,
        }
    }
}

impl RepeatInfo {
    /// Time from press to the first repeat.
    pub fn delay(&self) -> Duration {
        Duration::from_millis(self.delay.max(0) as u64)
    }

    /// Time between repeats, or `None` when repeat is disabled.
    pub fn interval(&self) -> Option<Duration> {
        const NANOS_PER_SECOND: u64 = 1_000_000_000;

        let rate = u64::try_from(self.rate).ok().filter(|&rate| rate > 0)?;

        Some(Duration::from_nanos((NANOS_PER_SECOND / rate).max(1)))
    }
}
