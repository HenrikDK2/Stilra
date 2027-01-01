//! The built-in idle policy stages.

use std::time::Duration;
use wm_settings::config::Idle as IdleConfig;

/// How many stages there are.
pub const COUNT: usize = 4;

/// The `idle { }` stages in the order they run.
#[derive(Clone, Copy)]
pub enum Stage {
    Dim,
    Lock,
    ScreenOff,
    Suspend,
}

impl Stage {
    pub const ALL: [Stage; COUNT] = [Self::Dim, Self::Lock, Self::ScreenOff, Self::Suspend];

    /// Position in [`Stage::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }

    /// How long without input until the stage runs; `None` while it is off.
    pub fn timeout(self, config: &IdleConfig) -> Option<Duration> {
        match self {
            Self::Dim => config.dim,
            Self::Lock => config.lock,
            Self::ScreenOff => config.screen_off,
            Self::Suspend => config.suspend,
        }
    }

    /// The name in traces.
    pub fn name(self) -> &'static str {
        match self {
            Self::Dim => "dim",
            Self::Lock => "lock",
            Self::ScreenOff => "screen-off",
            Self::Suspend => "suspend",
        }
    }
}
