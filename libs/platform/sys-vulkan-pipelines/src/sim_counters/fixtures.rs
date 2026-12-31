//! Unit tests can load independent Vulkan drivers concurrently. A test owns
//! its Rc-backed graphics tables and measures only commands on its thread.
use super::{COUNTERS, Counter};
use crate::ffi::Handle;
use std::cell::{Cell, RefCell};
use std::sync::atomic::AtomicUsize;

thread_local! {
    pub static REAL: [AtomicUsize; 9] = const { [const { AtomicUsize::new(0) }; 9] };
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static DELTAS: [Cell<u64>; COUNTERS] = const { [const { Cell::new(0) }; COUNTERS] };
    pub static IMAGE_EVENTS: RefCell<Vec<(Handle, &'static str)>> = const { RefCell::new(Vec::new()) };
}

/// Records per thread on the calling thread from now on: counters, image events and
/// instrumentation of the devices it opens. Unit tests only; nothing else calls it.
pub fn arm_test_hooks() {
    ARMED.set(true);
}

/// Whether this thread is a unit test's.
#[inline]
pub fn test_hooks() -> bool {
    cfg!(test) || ARMED.get()
}

pub fn add(counter: Counter, amount: u64) {
    DELTAS.with(|deltas| {
        let value = &deltas[counter as usize];
        value.set(value.get().wrapping_add(amount));
    });
}

pub fn take(counter: Counter) -> u64 {
    DELTAS.with(|deltas| deltas[counter as usize].take())
}

pub fn image_events() -> Vec<(Handle, &'static str)> {
    IMAGE_EVENTS.take()
}
