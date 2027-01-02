//! Host controls of the microbenchmark harness: an opt-in counting allocator, process context
//! switches, CPU affinity and fixture mappings. The only unsafe code `stilra-microbench` needs
//! lives here.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
use stilra_sys_runtime::syscall::{
    MAP_ANONYMOUS, MAP_FAILED, MAP_PRIVATE, PROT_READ, mmap, munmap, thread_id,
};

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
/// Live bytes since [`reset_peak`]; signed because earlier allocations may be freed afterwards.
static LIVE: AtomicI64 = AtomicI64::new(0);
static PEAK: AtomicI64 = AtomicI64::new(0);
/// Set while a test thread counts: the process's main thread is then libtest's harness, which
/// allocates on its own while the test runs.
static SKIP_MAIN: AtomicBool = AtomicBool::new(false);
/// The one thread that counts, or 0 for all of them.
static ONLY: AtomicU64 = AtomicU64::new(0);

fn on_main_thread() -> bool {
    thread_id() == u64::from(std::process::id())
}

/// Whether this thread's allocations count now.
fn counted() -> bool {
    if !COUNTING.load(Relaxed) || (SKIP_MAIN.load(Relaxed) && on_main_thread()) {
        return false;
    }

    let only = ONLY.load(Relaxed);
    only == 0 || only == thread_id()
}

/// The system allocator that also counts allocations while [`count_allocations`] is on; install
/// it with `#[global_allocator]`. Off, it costs one relaxed load per call.
pub struct CountingAlloc;

fn grow(bytes: usize, allocs: u64) {
    ALLOCS.fetch_add(allocs, Relaxed);
    BYTES.fetch_add(bytes as u64, Relaxed);
    let live = LIVE.fetch_add(bytes as i64, Relaxed) + bytes as i64;
    PEAK.fetch_max(live, Relaxed);
}

// SAFETY: every method forwards to `System` with the caller's arguments unchanged; the counters
// are atomics and never allocate.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if counted() {
            grow(layout.size(), 1);
        }
        // SAFETY: the caller upholds the `GlobalAlloc::alloc` contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if counted() {
            grow(layout.size(), 1);
        }
        // SAFETY: the caller upholds the `GlobalAlloc::alloc_zeroed` contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        if counted() {
            LIVE.fetch_sub(layout.size() as i64, Relaxed);
        }
        // SAFETY: the caller upholds the `GlobalAlloc::dealloc` contract.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if counted() {
            // One allocation of the new size; live bytes move by the difference.
            ALLOCS.fetch_add(1, Relaxed);
            BYTES.fetch_add(new_size as u64, Relaxed);
            let live = LIVE.fetch_add(new_size as i64 - layout.size() as i64, Relaxed)
                + new_size as i64
                - layout.size() as i64;
            PEAK.fetch_max(live, Relaxed);
        }
        // SAFETY: the caller upholds the `GlobalAlloc::realloc` contract.
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

/// Switch counting on or off for every thread. Switched on from another thread than the main one,
/// as in a libtest test, every thread counts but the main one.
pub fn count_allocations(on: bool) {
    if on {
        ONLY.store(0, Relaxed);
    }

    set_counting(on);
}

/// [`count_allocations`] for the calling thread alone, for work that stays on it: threads the
/// fixture started cannot then add to its count.
pub fn count_thread_allocations(on: bool) {
    if on {
        ONLY.store(thread_id(), Relaxed);
    }

    set_counting(on);
}

/// Switching off keeps `ONLY`: a thread that saw counting on just before must still see the
/// filter it counted under.
fn set_counting(on: bool) {
    SKIP_MAIN.store(on && !on_main_thread(), Relaxed);
    COUNTING.store(on, Relaxed);
}

/// Allocations and requested bytes counted so far (they only grow).
pub fn allocation_totals() -> (u64, u64) {
    (ALLOCS.load(Relaxed), BYTES.load(Relaxed))
}

/// Start a new peak: live bytes count from zero again.
pub fn reset_peak() {
    LIVE.store(0, Relaxed);
    PEAK.store(0, Relaxed);
}

/// Most live bytes since [`reset_peak`].
pub fn peak_bytes() -> u64 {
    PEAK.load(Relaxed).max(0) as u64
}

/// Resets and reads a simulated VRAM peak; see [`register_vram_probe`].
type VramProbe = (fn(), fn() -> u64);

static VRAM: std::sync::OnceLock<VramProbe> = std::sync::OnceLock::new();

/// Let a bench report VRAM: `reset` restarts the device-memory peak, `peak` returns the bytes
/// held above the start since. Benches of crates that allocate Vulkan memory call this once
/// (e.g. with `stilra_sys_vulkan::vk::{reset_memory_peak, memory_peak_growth}`); with
/// `--counters` the harness then adds a `vram_sim` metric. Figures are simulated on cloud hosts.
pub fn register_vram_probe(reset: fn(), peak: fn() -> u64) {
    let _ = VRAM.set((reset, peak));
}

/// Restart the registered VRAM peak; false when no probe is registered.
pub fn reset_vram_peak() -> bool {
    VRAM.get().map(|(reset, _)| reset()).is_some()
}

/// VRAM bytes held above the start since [`reset_vram_peak`], when a probe is registered.
pub fn vram_peak_bytes() -> Option<u64> {
    VRAM.get().map(|(_, peak)| peak())
}

/// Most extra counters a benchmark process can register.
pub const EXTRA_MAX: usize = 16;

type ExtraRead = fn(&mut [u64]);

static EXTRA: std::sync::OnceLock<(&'static [&'static str], ExtraRead)> =
    std::sync::OnceLock::new();

/// Register deterministic counters (for example simulated GPU work) that `--counters` reports
/// per iteration. `read` fills one ever-growing total per name. The first call wins.
pub fn register_extra(names: &'static [&'static str], read: ExtraRead) {
    assert!(
        names.len() <= EXTRA_MAX,
        "at most {EXTRA_MAX} extra counters"
    );
    let _ = EXTRA.set((names, read));
}

/// Names of the registered extra counters.
pub fn extra_names() -> &'static [&'static str] {
    EXTRA.get().map_or(&[], |(names, _)| names)
}

/// Totals of the registered extra counters, in name order.
pub fn extra_totals() -> [u64; EXTRA_MAX] {
    let mut totals = [0; EXTRA_MAX];

    if let Some((names, read)) = EXTRA.get() {
        read(&mut totals[..names.len()]);
    }

    totals
}

const RUSAGE_SELF: i32 = 0;

/// `struct rusage` on 64-bit Linux: two timevals, then fourteen longs.
#[repr(C)]
struct Rusage {
    times: [i64; 4],
    counters: [i64; 14],
}

unsafe extern "C" {
    fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    fn sched_getaffinity(pid: i32, size: usize, mask: *mut u64) -> i32;
    fn sched_setaffinity(pid: i32, size: usize, mask: *const u64) -> i32;
}

/// Voluntary and involuntary context switches of all threads of this process.
pub fn context_switches() -> Option<(u64, u64)> {
    let mut usage = Rusage {
        times: [0; 4],
        counters: [0; 14],
    };
    // SAFETY: `usage` matches the kernel layout and lives for the call.
    if unsafe { getrusage(RUSAGE_SELF, &mut usage) } != 0 {
        return None;
    }

    Some((usage.counters[12] as u64, usage.counters[13] as u64))
}

const MASK_WORDS: usize = 16;

/// CPUs this process may run on, ascending.
pub fn allowed_cpus() -> Vec<usize> {
    let mut mask = [0u64; MASK_WORDS];
    // SAFETY: the mask is `MASK_WORDS * 8` writable bytes; PID zero is the calling thread.
    if unsafe { sched_getaffinity(0, MASK_WORDS * 8, mask.as_mut_ptr()) } != 0 {
        return Vec::new();
    }

    (0..MASK_WORDS * 64)
        .filter(|cpu| mask[cpu / 64] >> (cpu % 64) & 1 == 1)
        .collect()
}

/// Restrict the calling thread, and the threads and children it creates later, to `cpus`.
pub fn pin_to_cpus(cpus: &[usize]) -> io::Result<()> {
    let mut mask = [0u64; MASK_WORDS];

    for &cpu in cpus {
        if cpu >= MASK_WORDS * 64 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        mask[cpu / 64] |= 1 << (cpu % 64);
    }

    if cpus.is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    // SAFETY: the mask is `MASK_WORDS * 8` readable bytes; PID zero is the calling thread.
    crate::syscall::check(unsafe { sched_setaffinity(0, MASK_WORDS * 8, mask.as_ptr()) }).map(drop)
}

/// `MAP_FIXED` from `<asm-generic/mman-common.h>`.
const MAP_FIXED: i32 = 0x10;
const PAGE: usize = 4096;

/// A reservation whose pages alternate protections, so no two neighbors merge and each page
/// is its own mapping whatever the C library does with its memory. Unmapped on drop.
///
/// ```
/// let pages = stilra_sys::bench_host::SplitPages::new(4).unwrap();
/// drop(pages);
/// ```
pub struct SplitPages {
    base: *mut std::ffi::c_void,
    bytes: usize,
}

impl SplitPages {
    /// Reserve `count` pages that cost the process `count` anonymous mappings.
    pub fn new(count: usize) -> io::Result<Self> {
        let bytes = count.checked_mul(PAGE).ok_or(io::ErrorKind::InvalidInput)?;
        // SAFETY: without MAP_FIXED the kernel picks an unused range.
        let base = unsafe { map_pages(std::ptr::null_mut(), bytes, 0, 0)? };
        let pages = Self { base, bytes };

        for page in (1..count).step_by(2) {
            let address = base.wrapping_byte_add(page * PAGE);
            // SAFETY: the page lies inside the reservation above, which nothing borrows.
            unsafe { map_pages(address, PAGE, PROT_READ, MAP_FIXED)? };
        }

        Ok(pages)
    }
}

impl Drop for SplitPages {
    fn drop(&mut self) {
        // SAFETY: the whole reservation `new` made; nothing borrows its pages.
        unsafe { munmap(self.base, self.bytes) };
    }
}

/// A private anonymous mapping.
///
/// # Safety
/// With `MAP_FIXED` in `flags`, the range must belong to the caller and hold nothing borrowed.
unsafe fn map_pages(
    address: *mut std::ffi::c_void,
    bytes: usize,
    protection: i32,
    flags: i32,
) -> io::Result<*mut std::ffi::c_void> {
    let flags = MAP_PRIVATE | MAP_ANONYMOUS | flags;
    // SAFETY: the caller upholds the range contract above.
    let mapped = unsafe { mmap(address, bytes, protection, flags, -1, 0) };

    if mapped.addr() == MAP_FAILED {
        Err(io::Error::last_os_error())
    } else {
        Ok(mapped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinning_narrows_the_allowed_set() {
        let all = allowed_cpus();
        assert!(!all.is_empty());
        // A child thread keeps the test thread (and the other tests) unpinned.
        let narrowed = std::thread::spawn(move || {
            pin_to_cpus(&all[..1]).unwrap();
            allowed_cpus()
        })
        .join()
        .unwrap();
        assert_eq!(narrowed.len(), 1);
        assert!(pin_to_cpus(&[]).is_err() && pin_to_cpus(&[100_000]).is_err());
    }

    #[test]
    fn split_pages_refuse_a_size_that_overflows() {
        for count in [(1 << 52) + 2, usize::MAX] {
            let error = SplitPages::new(count).err().unwrap();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn context_switches_grow_when_the_thread_sleeps() {
        let (before, _) = context_switches().unwrap();
        std::thread::park_timeout(std::time::Duration::from_millis(5));
        assert!(context_switches().unwrap().0 > before);
    }
}
