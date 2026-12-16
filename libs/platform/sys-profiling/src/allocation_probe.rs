//! Global allocator that records the largest single allocation and the peak
//! live bytes per thread.
//!
//! Test binaries install it to catch parsers that size buffers from untrusted
//! length fields.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static LARGEST: Cell<usize> = const { Cell::new(0) };
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static LIVE_AT_RESET: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// Forwards to the system allocator and remembers the biggest request made on
/// each thread since the last [`AllocationProbe::reset`].
///
/// ```text
/// use stilra_sys_profiling::allocation_probe::AllocationProbe;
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
        let live = LIVE.with(Cell::get);
        LIVE_AT_RESET.with(|base| base.set(live));
        PEAK.with(|peak| peak.set(live));
    }

    /// Most bytes live at once on this thread since `reset`, beyond those live
    /// at `reset`, or `None` when the probe is not the global allocator.
    pub fn peak() -> Option<usize> {
        INSTALLED
            .with(Cell::get)
            .then(|| (PEAK.with(Cell::get) - LIVE_AT_RESET.with(Cell::get)).max(0) as usize)
    }

    /// Biggest single allocation on this thread since `reset`, or `None` when
    /// the probe is not the global allocator.
    pub fn largest() -> Option<usize> {
        INSTALLED.with(Cell::get).then(|| LARGEST.with(Cell::get))
    }
}

fn record(size: usize) {
    INSTALLED.with(|installed| installed.set(true));
    LARGEST.with(|largest| largest.set(largest.get().max(size)));
}

/// Track live bytes: `grown` is added, `released` subtracted.
fn track(grown: usize, released: usize) {
    let live = LIVE.with(|live| {
        live.set(live.get() + grown as isize - released as isize);
        live.get()
    });
    PEAK.with(|peak| peak.set(peak.get().max(live)));
}

// SAFETY: every method forwards unchanged arguments to `System`, which upholds
// the `GlobalAlloc` contract. Recording touches only const-initialised
// thread-local `Cell`s, which never allocate.
unsafe impl GlobalAlloc for AllocationProbe {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());

        track(layout.size(), 0);

        // SAFETY: the caller's layout contract is passed through.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());

        track(layout.size(), 0);

        // SAFETY: the caller's layout contract is passed through.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        track(0, layout.size());

        // SAFETY: `pointer` and `layout` come from the matching `alloc`.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record(new_size);
        track(new_size, layout.size());

        // SAFETY: `pointer` and `layout` come from the matching `alloc`, and
        // the caller guarantees `new_size` is valid.
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}
