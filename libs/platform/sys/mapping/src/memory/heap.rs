//! glibc malloc tuning: fewer arenas and tighter trimming keep freed transient memory out of RSS.

#[cfg(target_env = "gnu")]
unsafe extern "C" {
    fn mallopt(param: i32, value: i32) -> i32;
}

/// `M_TRIM_THRESHOLD`, `M_TOP_PAD` and `M_ARENA_MAX` from `<malloc.h>`.
#[cfg(target_env = "gnu")]
const M_TRIM_THRESHOLD: i32 = -1;
#[cfg(target_env = "gnu")]
const M_TOP_PAD: i32 = -2;
#[cfg(target_env = "gnu")]
const M_ARENA_MAX: i32 = -8;

/// Cap malloc arenas at `arenas` and return top-of-heap memory beyond 1 MiB of slack.
///
/// Call once at startup, before worker threads allocate. Setting any of these
/// options disables glibc's dynamic trim-threshold growth, which otherwise lets
/// the heap hold tens of MiB after a large transient free.
///
/// ```
/// stilra_sys_mapping::memory::tune_heap(2);
/// ```
pub fn tune_heap(arenas: u32) {
    #[cfg(target_env = "gnu")]
    // SAFETY: mallopt only stores allocator parameters; the values are in range.
    unsafe {
        mallopt(M_ARENA_MAX, arenas.clamp(1, 64) as i32);
        mallopt(M_TRIM_THRESHOLD, 1 << 20);
        mallopt(M_TOP_PAD, 128 << 10);
    }

    #[cfg(not(target_env = "gnu"))]
    let _ = arenas;
}
