//! Sampling heap profiler: a `#[global_allocator]` that attributes live heap bytes to call sites.
//!
//! Like tcmalloc and heapprofd it counts bytes down per thread from a random interval
//! (exponential, mean 512 KiB by default). The allocation that exhausts the interval is
//! sampled: its frame-pointer call chain is stored with the pointer, and the sample is
//! dropped again when the pointer is freed. A sample of `size` bytes stands for
//! `size / (1 - exp(-size / mean))` bytes, so sums over live samples are unbiased
//! estimates of live bytes per call site.
//!
//! Cost: with sampling off every allocation pays one relaxed load; with it on, one
//! thread-local subtraction and compare, and every free one relaxed load of a counting
//! filter. Hook paths never allocate: tables and stacks live in static storage that
//! costs resident memory only for the pages actually used.
//!
//! ```text
//! use stilra_sys_profiling::heap_profile::SamplingAllocator;
//!
//! #[global_allocator]
//! static ALLOCATOR: SamplingAllocator = SamplingAllocator;
//! stilra_sys_profiling::heap_profile::enable(512 * 1024);
//! ```
mod snapshot;
mod stack;
mod tables;

pub use snapshot::{AllocatorStats, Site, Snapshot, allocator_stats, snapshot};
use stack::capture;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
};

use tables::{
    bucket, ensure_mapped, filter_add, filter_load, forget, locked_if_mapped, release_if_empty,
    store,
};

/// Most call-chain frames kept per sample.
pub const DEPTH: usize = 24;

/// Subsystem a sample belongs to, set by [`Tag`] around the code that allocates.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Subsystem {
    Untagged = 0,
    Wayland,
    Shm,
    Dmabuf,
    Render,
    Input,
    Fonts,
    Icons,
    Config,
    Profiler,
}

impl Subsystem {
    const ALL: [Self; 10] = [
        Self::Untagged,
        Self::Wayland,
        Self::Shm,
        Self::Dmabuf,
        Self::Render,
        Self::Input,
        Self::Fonts,
        Self::Icons,
        Self::Config,
        Self::Profiler,
    ];

    /// Stable name used in profile files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Untagged => "untagged",
            Self::Wayland => "wayland",
            Self::Shm => "shm",
            Self::Dmabuf => "dmabuf",
            Self::Render => "render",
            Self::Input => "input",
            Self::Fonts => "fonts",
            Self::Icons => "icons",
            Self::Config => "config",
            Self::Profiler => "profiler",
        }
    }

    fn from_index(index: u8) -> Self {
        Self::ALL
            .get(usize::from(index))
            .copied()
            .unwrap_or(Self::Untagged)
    }
}

/// Guard that labels allocations made on this thread with a subsystem until dropped.
pub struct Tag(Subsystem);

impl Tag {
    /// Tag allocations on this thread as `subsystem`; the previous tag returns on drop.
    pub fn new(subsystem: Subsystem) -> Self {
        Self(Subsystem::from_index(TAG.replace(subsystem as u8)))
    }
}

impl Drop for Tag {
    fn drop(&mut self) {
        TAG.set(self.0 as u8);
    }
}

thread_local! {
    // All thread-locals are `const`-initialised plain data: no lazy registration, no
    // destructor, safe to touch from inside the allocator and during thread teardown.
    static COUNTDOWN: Cell<i64> = const { Cell::new(0) };
    static RNG: Cell<u64> = const { Cell::new(0) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static TAG: Cell<u8> = const { Cell::new(0) };
    static STACK: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static MEAN: AtomicU64 = AtomicU64::new(512 * 1024);
static STARTED_NS: AtomicU64 = AtomicU64::new(0);
/// When the recording window ended (`mark_window_end`); 0 while it is open.
static STOPPED_NS: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);

/// Start sampling at process start: mean interval from `STILRA_HEAP_SAMPLE_KIB` (default
/// 512; `0` leaves the sampler off). Early start matters because allocations made before
/// sampling begins are never seen.
pub fn enable_from_env() {
    let kib = std::env::var("STILRA_HEAP_SAMPLE_KIB")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(512);

    if kib != 0 {
        enable(kib << 10);
    }
}

/// Start sampling with the given mean interval in bytes. Allocations made earlier are
/// not tracked, so they never show as live.
pub fn enable(mean_bytes: usize) {
    if !ensure_mapped() {
        return;
    }

    MEAN.store(mean_bytes.clamp(4096, 1 << 30) as u64, Relaxed);
    STARTED_NS.store(stilra_sys::time::monotonic_ns(), Relaxed);
    STOPPED_NS.store(0, Relaxed);
    ENABLED.store(true, std::sync::atomic::Ordering::Release);
}

/// End the recording window: `running_s` then reports the window, not the time until a late
/// dump. Sampling and live samples are untouched.
pub fn mark_window_end() {
    STOPPED_NS.store(stilra_sys::time::monotonic_ns(), Relaxed);
}

/// Seconds of the run's wall span: from the window start to its end, or to `now` while open.
fn running_seconds(started: u64, stopped: u64, now: u64) -> u64 {
    let end = if stopped == 0 { now } else { stopped.min(now) };
    end.saturating_sub(started) / 1_000_000_000
}

/// Stop taking new samples. Live samples stay until freed; resident table pages are
/// released immediately when no live samples remain.
pub fn disable() {
    ENABLED.store(false, std::sync::atomic::Ordering::Release);
    release_if_empty();
}

/// Whether new allocations are being sampled.
pub fn enabled() -> bool {
    ENABLED.load(Relaxed)
}

fn next_interval() -> i64 {
    let mut state = RNG.get();

    if state == 0 {
        let marker = 0u8;
        state = stilra_sys::time::monotonic_ns() ^ ((&raw const marker).addr() as u64) | 1;
    }

    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    RNG.set(state);

    // Uniform in (0, 1], then exponential with the configured mean.
    let uniform = ((state >> 11) as f64 + 1.0) / (1u64 << 53) as f64;
    let mean = MEAN.load(Relaxed) as f64;

    ((-uniform.ln() * mean) as i64).max(1)
}

#[inline(always)]
fn on_alloc(pointer: *mut u8, size: usize) {
    if pointer.is_null() || !ENABLED.load(Relaxed) {
        return;
    }

    let left = COUNTDOWN.get() - size as i64;

    if left > 0 {
        COUNTDOWN.set(left);
    } else {
        sample(pointer, size);
    }
}

#[cold]
#[inline(never)]
fn sample(pointer: *mut u8, size: usize) {
    let first = COUNTDOWN.get() == 0;
    COUNTDOWN.set(next_interval());

    // The thread's first allocation after enabling only arms the countdown; sampling it
    // would bias small programs, and nested allocations from the sampler are skipped.
    if first || BUSY.replace(true) {
        return;
    }

    let mut frames = [0usize; DEPTH];
    let depth = capture(&mut frames);
    let mean = MEAN.load(Relaxed) as f64;
    let weight = size as f64 / (1.0 - (-(size as f64) / mean).exp());
    let at_ns = stilra_sys::time::monotonic_ns();
    let stored = locked_if_mapped(|tables| {
        store(
            tables,
            pointer.addr(),
            weight as u64,
            at_ns,
            &frames[..depth],
        )
    })
    .unwrap_or(false);

    if stored {
        filter_add(bucket(pointer.addr()), 1);
        LIVE.fetch_add(1, Relaxed);
    } else {
        DROPPED.fetch_add(1, Relaxed);
    }

    BUSY.set(false);
}

#[inline(always)]
fn on_free(pointer: *mut u8) {
    if LIVE.load(Relaxed) == 0 || filter_load(bucket(pointer.addr())) == 0 {
        return;
    }

    forget(pointer);
}

/// Global allocator that forwards to the system allocator and samples allocations.
pub struct SamplingAllocator;

// SAFETY: every method forwards unchanged arguments to `System`, which upholds the
// `GlobalAlloc` contract. Bookkeeping touches only static storage and const thread-locals,
// and never allocates.
unsafe impl GlobalAlloc for SamplingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's layout contract is passed through.
        let pointer = unsafe { System.alloc(layout) };
        on_alloc(pointer, layout.size());

        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's layout contract is passed through.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        on_alloc(pointer, layout.size());

        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        on_free(pointer);

        // SAFETY: `pointer` and `layout` come from the matching `alloc`.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // Forget first: once `realloc` returns, another thread may reuse the old address.
        on_free(pointer);

        // SAFETY: `pointer` and `layout` come from the matching `alloc`, and the caller
        // guarantees `new_size` is valid.
        let moved = unsafe { System.realloc(pointer, layout, new_size) };
        on_alloc(moved, new_size);

        moved
    }
}

#[cfg(test)]
mod window_tests {
    use super::running_seconds;

    #[test]
    fn running_span_stops_at_the_window_end_not_the_dump() {
        let s = 1_000_000_000;
        // Window 87 s long, dump 273 s after it ended.
        assert_eq!(running_seconds(10 * s, 97 * s, 370 * s), 87);
        assert_eq!(running_seconds(10 * s, 0, 100 * s), 90);
    }
}
