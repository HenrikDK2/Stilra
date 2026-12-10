//! Event loops report to the harness virtual clock whether they are inside a dispatch
//! (feature `test-switches`, journey builds only).
use std::cell::Cell;

/// Whether this thread's loop returned from a blocking wait and is dispatching; a thread
/// that ends mid-dispatch gives its count back on exit.
struct Dispatching(Cell<bool>);

impl Dispatching {
    fn set(&self, busy: bool) {
        if self.0.replace(busy) != busy
            && let Some(clock) = crate::vclock::get()
        {
            clock.dispatching(busy);
        }
    }
}

impl Drop for Dispatching {
    fn drop(&mut self) {
        self.set(false);
    }
}

thread_local! {
    static DISPATCHING: Dispatching = const { Dispatching(Cell::new(false)) };
}

/// Held across one blocking wait: idle while parked, busy again once it returns.
pub(super) struct Park;

impl Park {
    pub(super) fn new() -> Self {
        let _ = DISPATCHING.try_with(|state| state.set(false));
        Self
    }
}

impl Drop for Park {
    fn drop(&mut self) {
        // `try_with`: a wait can end while the thread's locals are being torn down.
        let _ = DISPATCHING.try_with(|state| state.set(true));
    }
}
