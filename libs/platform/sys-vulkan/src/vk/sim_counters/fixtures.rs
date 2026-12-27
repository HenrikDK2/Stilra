//! Unit tests can load independent Vulkan drivers concurrently. A test owns
//! its Rc-backed graphics tables and measures only commands on its thread.
use super::{AtomicUsize, COUNTERS, Cell, Counter, Handle};
use std::cell::RefCell;

thread_local! {
    pub(super) static REAL: [AtomicUsize; 9] = const { [const { AtomicUsize::new(0) }; 9] };
    static DELTAS: [Cell<u64>; COUNTERS] = const { [const { Cell::new(0) }; COUNTERS] };
    pub(super) static IMAGE_EVENTS: RefCell<Vec<(Handle, &'static str)>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn add(counter: Counter, amount: u64) {
    DELTAS.with(|deltas| {
        let value = &deltas[counter as usize];
        value.set(value.get().wrapping_add(amount));
    });
}

pub(super) fn take(counter: Counter) -> u64 {
    DELTAS.with(|deltas| deltas[counter as usize].take())
}

pub(in crate::vk) fn image_events() -> Vec<(Handle, &'static str)> {
    IMAGE_EVENTS.take()
}
