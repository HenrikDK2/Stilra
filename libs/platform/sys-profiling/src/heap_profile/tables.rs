//! Static sample tables: live pointers, distinct call chains and the freeing filter.
use super::{DEPTH, LIVE, TAG};
use std::{
    cell::UnsafeCell,
    sync::atomic::{
        AtomicBool, AtomicU16,
        Ordering::{Acquire, Relaxed, Release},
    },
};

/// Live samples the table holds; further samples are counted in `dropped` and lost.
pub(super) const ENTRIES: usize = 1 << 15;
const _: () = assert!(ENTRIES <= u16::MAX as usize);

/// Distinct call chains kept.
pub(super) const STACKS: usize = 1 << 12;

/// Counting filter size, so frees of unsampled pointers skip the table lock.
pub(super) const FILTER: usize = 1 << 16;

pub(super) static LOCK: AtomicBool = AtomicBool::new(false);
pub(super) static FILTER_COUNTS: [AtomicU16; FILTER] = [const { AtomicU16::new(0) }; FILTER];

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

pub(super) struct Shared(UnsafeCell<Tables>);

// SAFETY: every access happens with `LOCK` held.
unsafe impl Sync for Shared {}

pub(super) static TABLES: Shared = Shared(UnsafeCell::new(Tables {
    entries: [Entry {
        pointer: EMPTY,
        weight: 0,
        at_ns: 0,
        stack: 0,
        tag: 0,
    }; ENTRIES],
    stacks: [Stack {
        hash: 0,
        depth: 0,
        frames: [0; DEPTH],
    }; STACKS],
    used_stacks: 0,
}));

/// Runs `body` with the table lock held. `body` must not allocate.
pub(super) fn locked<R>(body: impl FnOnce(&mut Tables) -> R) -> R {
    while LOCK.swap(true, Acquire) {
        std::hint::spin_loop();
    }

    // SAFETY: the lock gives this thread exclusive access.
    let result = body(unsafe { &mut *TABLES.0.get() });
    LOCK.store(false, Release);

    result
}

pub(super) fn bucket(pointer: usize) -> usize {
    (pointer >> 4).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (usize::BITS - FILTER.ilog2())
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
    let removed = locked(|tables| {
        for step in 0..ENTRIES {
            let slot = &mut tables.entries[(address >> 4).wrapping_add(step) % ENTRIES];

            if slot.pointer == address {
                slot.pointer = TOMBSTONE;
                return true;
            }

            if slot.pointer == EMPTY {
                break;
            }
        }

        false
    });

    if removed {
        FILTER_COUNTS[bucket(address)].fetch_sub(1, Relaxed);
        LIVE.fetch_sub(1, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_counts_do_not_wrap_at_256_collisions() {
        let slot = &FILTER_COUNTS[FILTER - 1];
        for _ in 0..300 {
            slot.fetch_add(1, Relaxed);
        }
        assert!(slot.load(Relaxed) >= 300);
        slot.fetch_sub(300, Relaxed);
    }
}
