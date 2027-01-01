//! Unit tests draw on many threads at once. A test owns its Rc-backed graphics
//! tables and measures only commands on its thread.
use super::{COUNTERS, Counter};
use std::cell::Cell;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;

// Independent Vulkan drivers, loaded by this crate's own tests only.
#[cfg(test)]
thread_local! {
    pub static REAL: [AtomicUsize; 9] = const { [const { AtomicUsize::new(0) }; 9] };
}

thread_local! {
    static DELTAS: [Cell<u64>; COUNTERS] = const { [const { Cell::new(0) }; COUNTERS] };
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
