//! Live heap by call site and glibc allocator totals, read at dump time.
use super::{
    BUSY, DROPPED, LIVE, MEAN, STARTED_NS, STOPPED_NS, Subsystem,
    tables::{Entry, Stack, TOMBSTONE, locked_if_mapped},
};

use std::sync::atomic::Ordering::Relaxed;

#[cfg(target_env = "gnu")]
unsafe extern "C" {
    fn mallinfo2() -> MallInfo;
}

/// `struct mallinfo2` from `<malloc.h>`.
#[cfg(target_env = "gnu")]
#[repr(C)]
struct MallInfo {
    arena: usize,
    ordblks: usize,
    smblks: usize,
    hblks: usize,
    hblkhd: usize,
    usmblks: usize,
    fsmblks: usize,
    uordblks: usize,
    fordblks: usize,
    keepcost: usize,
}

/// Bytes the glibc allocator holds, summed over all arenas.
#[derive(Copy, Clone, Debug, Default)]
pub struct AllocatorStats {
    /// Heap memory obtained from the kernel with `brk` and arena mappings.
    pub system: usize,
    /// Bytes handed out by `malloc` and not freed.
    pub in_use: usize,
    /// Free bytes the allocator keeps instead of returning them.
    pub free: usize,
    /// Bytes in individually mapped large chunks.
    pub mapped: usize,
    /// Top-of-heap bytes `malloc_trim` could release.
    pub releasable: usize,
}

/// Allocator totals, or `None` when the C library is not glibc.
pub fn allocator_stats() -> Option<AllocatorStats> {
    #[cfg(target_env = "gnu")]
    {
        // SAFETY: `mallinfo2` takes no arguments and is thread-safe.
        let info = unsafe { mallinfo2() };
        Some(AllocatorStats {
            system: info.arena,
            in_use: info.uordblks,
            free: info.fordblks,
            mapped: info.hblkhd,
            releasable: info.keepcost,
        })
    }

    #[cfg(not(target_env = "gnu"))]
    None
}

/// One call chain with the live bytes it owns.
#[derive(Clone, Debug)]
pub struct Site {
    /// Return addresses, innermost first. Includes the allocator's own frames.
    pub frames: Vec<usize>,
    pub subsystem: Subsystem,
    /// Estimated live bytes (sum of unbiased sample weights).
    pub live_bytes: u64,
    /// Samples behind the estimate.
    pub samples: u64,
    /// Estimated live bytes allocated in the last 60 s.
    pub recent_bytes: u64,
    /// Age in seconds of the oldest live sample.
    pub oldest_age_s: u64,
}

/// Live heap by call site at one instant.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub sites: Vec<Site>,
    pub mean_bytes: u64,
    pub live_samples: usize,
    pub dropped: u64,
    pub running_s: u64,
}

/// Aggregate live samples by call chain and subsystem, largest first.
pub fn snapshot() -> Snapshot {
    // Reserve outside the lock: the allocator must not re-enter it.
    let mut copy: Vec<Entry> = Vec::with_capacity(LIVE.load(Relaxed) + 256);
    let guard = BUSY.replace(true);

    locked_if_mapped(|tables| {
        for entry in tables
            .entries
            .iter()
            .filter(|entry| entry.pointer > TOMBSTONE)
        {
            if copy.len() == copy.capacity() {
                break;
            }

            copy.push(*entry);
        }
    });

    let now = stilra_sys::time::monotonic_ns();
    let mut wanted: Vec<u32> = copy.iter().map(|entry| entry.stack).collect();
    wanted.sort_unstable();
    wanted.dedup();

    // Reserve only the live stack count, before taking the table lock.
    let mut stacks: Vec<Stack> = Vec::with_capacity(wanted.len());
    let mut index_of = std::collections::HashMap::with_capacity(wanted.len());
    locked_if_mapped(|tables| {
        for &index in &wanted {
            if stacks.len() == stacks.capacity() {
                break;
            }

            index_of.insert(index, stacks.len());
            stacks.push(tables.stacks[index as usize]);
        }
    });
    BUSY.set(guard);

    let mut grouped: std::collections::HashMap<(u32, u8), Site> = std::collections::HashMap::new();

    for entry in &copy {
        let Some(&slot) = index_of.get(&entry.stack) else {
            continue;
        };

        let stack = &stacks[slot];
        let site = grouped
            .entry((entry.stack, entry.tag))
            .or_insert_with(|| Site {
                frames: stack.frames[..stack.depth].to_vec(),
                subsystem: Subsystem::from_index(entry.tag),
                live_bytes: 0,
                samples: 0,
                recent_bytes: 0,
                oldest_age_s: 0,
            });
        let age = now.saturating_sub(entry.at_ns) / 1_000_000_000;
        site.live_bytes += entry.weight;
        site.samples += 1;

        if age < 60 {
            site.recent_bytes += entry.weight;
        }

        site.oldest_age_s = site.oldest_age_s.max(age);
    }

    let mut sites: Vec<Site> = grouped.into_values().collect();
    sites.sort_unstable_by_key(|site| std::cmp::Reverse(site.live_bytes));

    Snapshot {
        sites,
        mean_bytes: MEAN.load(Relaxed),
        live_samples: copy.len(),
        dropped: DROPPED.load(Relaxed),
        running_s: super::running_seconds(STARTED_NS.load(Relaxed), STOPPED_NS.load(Relaxed), now),
    }
}
