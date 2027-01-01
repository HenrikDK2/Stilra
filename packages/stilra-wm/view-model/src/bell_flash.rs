//! The bell flash in progress and whether the config enables it. No `State`.

use stilra_sys::event::Timer;

pub struct Flash {
    pub enabled: bool,
    pub timer: Option<Timer>,
    pub output: Option<u32>,
    pub duration_ns: u64,
}

impl Default for Flash {
    fn default() -> Self {
        Self {
            enabled: false,
            timer: None,
            output: None,
            duration_ns: 100_000_000,
        }
    }
}
