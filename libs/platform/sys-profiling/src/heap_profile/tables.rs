//! Lazily mapped sample tables: live pointers, distinct call chains and the freeing filter.
use super::{DEPTH, ENABLED, LIVE, TAG};
use std::{
    ffi::c_void,
    ptr,
    sync::atomic::{
        AtomicBool, AtomicPtr, AtomicU16,
        Ordering::{Acquire, Relaxed, Release},
    },
};
use stilra_sys::syscall::{MAP_ANONYMOUS, MAP_FAILED, MAP_PRIVATE, PROT_READ, PROT_WRITE, mmap};

unsafe extern "C" {
    fn madvise(addr: *mut c_void, len: usize, advice: i32) -> i32;
}

const MADV_DONTNEED: i32 = 4;
const PAGE_SIZE: usize = 4096;

/// Live samples the table holds; further samples are counted in `dropped` and lost.
pub(super) const ENTRIES: usize = 1 << 15;
const _: () = assert!(ENTRIES <= u16::MAX as usize);

/// Distinct call chains kept.
pub(super) const STACKS: usize = 1 << 12;

/// Counting filter size, so frees of unsampled pointers skip the table lock.
pub(super) const FILTER: usize = 1 << 16;

pub(super) static LOCK: AtomicBool = AtomicBool::new(false);
static FILTER_PTR: AtomicPtr<AtomicU16> = AtomicPtr::new(ptr::null_mut());
static TABLES_PTR: AtomicPtr<Tables> = AtomicPtr::new(ptr::null_mut());

pub(super) const EMPTY: usize = 0;
pub(super) const TOMBSTONE: usize = 1;

#[derive(Copy, Clone)]
pub(super) struct Entry {
    pub(super) pointer: usize,
    pub(super) weight: u64,
    pub(super) at_ns: u64,
    pub(super) stack: u32,
    pub(super) tag: u8,
}

#[derive(Copy, Clone)]
pub(super) struct Stack {
    pub(super) hash: u64,
    pub(super) depth: usize,
    pub(super) frames: [usize; DEPTH],
}

pub(super) struct Tables {
    pub(super) entries: [Entry; ENTRIES],
    pub(super) stacks: [Stack; STACKS],
    pub(super) used_stacks: usize,
}

const fn page_round(bytes: usize) -> usize {
    (bytes + PAGE_SIZE - 1) & !(PAGE_SIZE - 1)
}

const TABLES_BYTES: usize = page_round(size_of::<Tables>());
const FILTER_BYTES: usize = page_round(FILTER * size_of::<AtomicU16>());

fn mmap_zeroed(len: usize) -> *mut c_void {
    // SAFETY: anonymous private mapping with no fd returns zero-filled page-aligned memory.
    let pointer = unsafe {
        mmap(
            ptr::null_mut(),
            len,
            PROT_READ | PROT_WRITE,
            MAP_PRIVATE | MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    if pointer.addr() == MAP_FAILED {
        ptr::null_mut()
    } else {
        pointer
    }
}

fn with_lock<R>(body: impl FnOnce() -> R) -> R {
    while LOCK.swap(true, Acquire) {
        std::hint::spin_loop();
    }

    let result = body();
    LOCK.store(false, Release);
    result
}

/// Map sample tables and counting filter on demand. Safe before enabling sampling.
#[cfg(test)]
pub(super) fn ensure_mapped() -> bool {
    with_lock(ensure_mapped_locked)
}

fn ensure_mapped_locked() -> bool {
    if TABLES_PTR.load(Relaxed).is_null() {
        let pointer = mmap_zeroed(TABLES_BYTES).cast::<Tables>();
        if !pointer.is_null() {
            TABLES_PTR.store(pointer, Release);
        }
    }

    if FILTER_PTR.load(Relaxed).is_null() {
        let pointer = mmap_zeroed(FILTER_BYTES).cast::<AtomicU16>();
        if !pointer.is_null() {
            FILTER_PTR.store(pointer, Release);
        }
    }

    !TABLES_PTR.load(Relaxed).is_null() && !FILTER_PTR.load(Relaxed).is_null()
}

/// Map tables (if needed) and enable sampling under `LOCK` so concurrent release cannot race.
pub(super) fn enable_locked(update: impl FnOnce()) -> bool {
    with_lock(|| {
        let ok = ensure_mapped_locked();
        if ok {
            update();
            ENABLED.store(true, Release);
        }
        ok
    })
}

/// Disable sampling and release resident pages if empty, serialized under `LOCK`.
pub(super) fn disable_and_release() -> bool {
    with_lock(|| {
        ENABLED.store(false, Release);
        release_locked_if_empty()
    })
}

/// Return resident pages of both mappings to the kernel when disabled and empty.
/// Virtual addresses stay mapped so concurrent `on_free` reads never fault.
#[cfg(test)]
pub(super) fn release_if_empty() -> bool {
    with_lock(release_locked_if_empty)
}

fn release_locked_if_empty() -> bool {
    if LIVE.load(Acquire) != 0 || ENABLED.load(Acquire) {
        return false;
    }

    let tables = TABLES_PTR.load(Relaxed);
    let filter = FILTER_PTR.load(Relaxed);

    if !tables.is_null() {
        // SAFETY: LOCK is held exclusively and the mapping spans TABLES_BYTES.
        unsafe {
            madvise(tables.cast(), TABLES_BYTES, MADV_DONTNEED);
        }
    }

    if !filter.is_null() {
        // SAFETY: mapping stays valid (zero-filled on fault) so concurrent atomic reads stay sound.
        unsafe {
            madvise(filter.cast(), FILTER_BYTES, MADV_DONTNEED);
        }
    }

    !tables.is_null() || !filter.is_null()
}

/// Store a sample and update `FILTER_COUNTS` + `LIVE` under the same `LOCK`.
/// Returns `None` when disabled or unmapped, `Some(true)` on insert, `Some(false)` when full.
pub(super) fn record(pointer: usize, weight: u64, at_ns: u64, frames: &[usize]) -> Option<bool> {
    if !ENABLED.load(Acquire) || TABLES_PTR.load(Acquire).is_null() {
        return None;
    }

    with_lock(|| {
        if !ENABLED.load(Acquire) {
            return None;
        }
        let table = TABLES_PTR.load(Relaxed);
        (!table.is_null()).then(|| {
            // SAFETY: `LOCK` gives exclusive access; zero-filled mmap is valid for `Tables`.
            let stored = store(unsafe { &mut *table }, pointer, weight, at_ns, frames);
            if stored {
                filter_add(bucket(pointer), 1);
                LIVE.fetch_add(1, Release);
            }
            stored
        })
    })
}

/// Runs `body` with the table lock held if tables are mapped. `body` must not allocate.
pub(super) fn locked_if_mapped<R>(body: impl FnOnce(&mut Tables) -> R) -> Option<R> {
    if TABLES_PTR.load(Acquire).is_null() {
        return None;
    }

    with_lock(|| {
        let pointer = TABLES_PTR.load(Relaxed);
        // SAFETY: `LOCK` gives exclusive access; zero-filled mmap is valid for `Tables`.
        (!pointer.is_null()).then(|| body(unsafe { &mut *pointer }))
    })
}

pub(super) fn bucket(pointer: usize) -> usize {
    (pointer >> 4).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (usize::BITS - FILTER.ilog2())
}

#[inline(always)]
pub(super) fn filter_load(index: usize) -> u16 {
    let base = FILTER_PTR.load(Acquire);
    if base.is_null() {
        return 0;
    }

    // SAFETY: `index < FILTER` and the mapping spans `FILTER_BYTES` for process lifetime.
    unsafe { (*base.add(index)).load(Relaxed) }
}

pub(super) fn filter_add(index: usize, delta: u16) {
    let base = FILTER_PTR.load(Acquire);
    if !base.is_null() {
        // SAFETY: `index < FILTER` and the mapping spans `FILTER_BYTES`.
        unsafe {
            (*base.add(index)).fetch_add(delta, Relaxed);
        }
    }
}

pub(super) fn filter_sub(index: usize, delta: u16) {
    let base = FILTER_PTR.load(Acquire);
    if !base.is_null() {
        // SAFETY: `index < FILTER` and the mapping spans `FILTER_BYTES`.
        unsafe {
            (*base.add(index)).fetch_sub(delta, Relaxed);
        }
    }
}

pub(super) fn store(
    tables: &mut Tables,
    pointer: usize,
    weight: u64,
    at_ns: u64,
    frames: &[usize],
) -> bool {
    let hash = frames.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, frame| {
        (hash ^ *frame as u64).wrapping_mul(0x100_0000_01b3)
    });
    let mut stack = None;

    for step in 0..STACKS {
        let index = (hash as usize).wrapping_add(step) % STACKS;
        let slot = &mut tables.stacks[index];

        if slot.depth == 0 {
            slot.hash = hash;
            slot.depth = frames.len().max(1);
            slot.frames[..frames.len()].copy_from_slice(frames);
            tables.used_stacks += 1;
            stack = Some(index);
            break;
        }

        if slot.hash == hash
            && slot.depth == frames.len().max(1)
            && slot.frames[..frames.len()] == *frames
        {
            stack = Some(index);
            break;
        }
    }

    let Some(stack) = stack else {
        return false;
    };

    for step in 0..ENTRIES {
        let slot = &mut tables.entries[(pointer >> 4).wrapping_add(step) % ENTRIES];

        if slot.pointer <= TOMBSTONE {
            *slot = Entry {
                pointer,
                weight,
                at_ns,
                stack: stack as u32,
                tag: TAG.get(),
            };
            return true;
        }
    }

    false
}

#[cold]
#[inline(never)]
pub(super) fn forget(pointer: *mut u8) {
    let address = pointer.addr();
    if TABLES_PTR.load(Acquire).is_null() {
        return;
    }

    with_lock(|| {
        let table = TABLES_PTR.load(Relaxed);
        if table.is_null() {
            return;
        }
        // SAFETY: `LOCK` gives exclusive access; zero-filled mmap is valid for `Tables`.
        let tables = unsafe { &mut *table };
        for step in 0..ENTRIES {
            let slot = &mut tables.entries[(address >> 4).wrapping_add(step) % ENTRIES];
            if slot.pointer == address {
                slot.pointer = TOMBSTONE;
                filter_sub(bucket(address), 1);
                if LIVE.fetch_sub(1, Release) == 1 && !ENABLED.load(Acquire) {
                    release_locked_if_empty();
                }
                break;
            }
            if slot.pointer == EMPTY {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" {
        fn mincore(addr: *mut c_void, length: usize, vec: *mut u8) -> i32;
    }

    #[test]
    fn filter_counts_do_not_wrap_at_256_collisions() {
        assert!(ensure_mapped());
        let index = FILTER - 1;
        filter_add(index, 300);
        assert!(filter_load(index) >= 300);
        filter_sub(index, 300);
    }

    #[test]
    fn release_if_empty_drops_resident_pages() {
        ENABLED.store(false, Release);
        assert!(ensure_mapped());
        let filter = FILTER_PTR.load(Acquire);
        let tables = TABLES_PTR.load(Acquire);
        // Touch a page in each mapping.
        filter_add(0, 1);
        locked_if_mapped(|data| data.used_stacks = 1).unwrap();
        filter_sub(0, 1);

        if LIVE.load(Acquire) == 0 && !ENABLED.load(Acquire) {
            assert!(release_if_empty());
            let mut vec = [0u8; 1];
            // SAFETY: `filter` is page-aligned and maps at least `PAGE_SIZE`; `vec` holds 1 byte.
            let res_filter = unsafe { mincore(filter.cast(), PAGE_SIZE, vec.as_mut_ptr()) };
            assert_eq!(res_filter, 0);
            assert_eq!(vec[0] & 1, 0, "filter page stayed resident after release");
            // SAFETY: `tables` is page-aligned and maps at least `PAGE_SIZE`; `vec` holds 1 byte.
            let res_tables = unsafe { mincore(tables.cast(), PAGE_SIZE, vec.as_mut_ptr()) };
            assert_eq!(res_tables, 0);
            assert_eq!(vec[0] & 1, 0, "tables page stayed resident after release");
        }
    }
}
