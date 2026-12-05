//! Global allocator that records the largest single allocation per thread.
//!
//! Test binaries install it to catch parsers that size buffers from untrusted
//! length fields.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static LARGEST: Cell<usize> = const { Cell::new(0) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// Forwards to the system allocator and remembers the biggest request made on
/// each thread since the last [`AllocationProbe::reset`].
///
/// ```
/// use stilra_sys::allocation_probe::AllocationProbe;
///
/// #[global_allocator]
/// static ALLOCATOR: AllocationProbe = AllocationProbe;
///
/// AllocationProbe::reset();
/// drop(vec![0u8; 4096]);
/// assert!(AllocationProbe::largest().unwrap() >= 4096);
/// ```
pub struct AllocationProbe;

impl AllocationProbe {
    /// Forgets earlier allocations on this thread.
    pub fn reset() {
        LARGEST.with(|largest| largest.set(0));
    }

    /// Biggest single allocation on this thread since `reset`, or `None` when
    /// the probe is not the global allocator.
    pub fn largest() -> Option<usize> {
        INSTALLED
            .with(Cell::get)
            .then(|| LARGEST.with(Cell::get))
    }
}

fn record(size: usize) {
    INSTALLED.with(|installed| installed.set(true));
    LARGEST.with(|largest| largest.set(largest.get().max(size)));
}

// SAFETY: every method forwards unchanged arguments to `System`, which upholds
// the `GlobalAlloc` contract. Recording touches only const-initialised
// thread-local `Cell`s, which never allocate.
unsafe impl GlobalAlloc for AllocationProbe {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());

        // SAFETY: the caller's layout contract is passed through.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());

        // SAFETY: the caller's layout contract is passed through.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` and `layout` come from the matching `alloc`.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record(new_size);

        // SAFETY: `pointer` and `layout` come from the matching `alloc`, and
        // the caller guarantees `new_size` is valid.
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}
