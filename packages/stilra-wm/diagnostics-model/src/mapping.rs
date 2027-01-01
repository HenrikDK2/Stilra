//! The one timer behind the deadlines the compositor watches.
use stilra_sys::event::Timer;

#[derive(Default)]
pub struct Mapping {
    pub timer: Option<Timer>,
    pub armed: Option<u64>,
    /// A deadline moved: the timer is set again on the next pass.
    pub changed: bool,
}

impl Mapping {
    #[inline]
    pub fn reschedule(&mut self) {
        self.changed = true;
    }
}
