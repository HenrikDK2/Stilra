//! Per-source wakeup counters for profiled event loops.
//!
//! Counting is off until [`set_wakeup_counting`]; then every epoll wakeup bumps a total and a
//! per-second bucket for its token. State is fixed-size and never allocates on the hot path.
use std::sync::{
    Mutex, OnceLock,
    atomic::{
        AtomicBool, AtomicU8, AtomicU64,
        Ordering::{Acquire, Relaxed, Release},
    },
};

use super::dispatch_cpu::{self, CpuStats, Stats};
use crate::{scheduling::thread_cpu_ns, time::monotonic_ns};

const SLOTS: usize = 64;
const SECONDS: usize = 32;
const COUNT_BITS: u32 = 24;
const COUNT_MASK: u64 = (1 << COUNT_BITS) - 1;
const SECOND: u64 = 1_000_000_000;
/// Log2 handler-time buckets: under 1 µs up to 2^(n-2) µs, the last one open-ended (≥ 16 ms).
pub const HANDLER_BUCKETS: usize = 16;

static ENABLED: AtomicBool = AtomicBool::new(false);
static TABLE: [Slot; SLOTS] = [const { Slot::new() }; SLOTS];

const FREE: u8 = 0;
const CLAIMED: u8 = 1;
const READY: u8 = 2;

struct Slot {
    /// Slot 0 is reserved for epoll timeouts; others hold one token once `state` is ready.
    state: AtomicU8,
    key: AtomicU64,
    total: AtomicU64,
    name: OnceLock<&'static str>,
    /// `second << 24 | count`.
    buckets: [AtomicU64; SECONDS],
    /// Handler time of this token's wakes: total ns and a log2 histogram (bucket `n` holds
    /// handlers of `2^(n-1)..2^n` µs; bucket 0 is under 1 µs, the last one open-ended).
    busy_ns: AtomicU64,
    handled: [AtomicU64; HANDLER_BUCKETS],
    /// Thread CPU time per dispatch of this token.
    cpu: Stats,
}

impl Slot {
    const fn new() -> Self {
        Self {
            state: AtomicU8::new(FREE),
            key: AtomicU64::new(0),
            total: AtomicU64::new(0),
            name: OnceLock::new(),
            buckets: [const { AtomicU64::new(0) }; SECONDS],
            busy_ns: AtomicU64::new(0),
            handled: [const { AtomicU64::new(0) }; HANDLER_BUCKETS],
            cpu: Stats::new(),
        }
    }

    fn handled(&self, ns: u64) {
        self.busy_ns.fetch_add(ns, Relaxed);
        let bucket = (u64::BITS - (ns / 1000).leading_zeros()) as usize;
        self.handled[bucket.min(HANDLER_BUCKETS - 1)].fetch_add(1, Relaxed);
    }

    fn add(&self, second: u64) {
        self.total.fetch_add(1, Relaxed);
        let bucket = &self.buckets[(second % SECONDS as u64) as usize];
        let mut seen = bucket.load(Relaxed);

        loop {
            let next = if seen >> COUNT_BITS == second {
                seen.saturating_add(1)
                    .min((second << COUNT_BITS) | COUNT_MASK)
            } else {
                (second << COUNT_BITS) | 1
            };

            match bucket.compare_exchange_weak(seen, next, Relaxed, Relaxed) {
                Ok(_) => return,
                Err(current) => seen = current,
            }
        }
    }
}

/// One counted wakeup source.
#[derive(Debug, Clone)]
pub struct WakeupSource {
    /// Registered name; `None` for an unnamed token.
    pub name: Option<&'static str>,
    /// Epoll token, or `None` for the timeout source.
    pub token: Option<u64>,
    pub total: u64,
    /// Total handler time and its log2 histogram ([`HANDLER_BUCKETS`]); zero unless the loop
    /// reports it through [`handler_done`].
    pub busy_ns: u64,
    pub handled: [u64; HANDLER_BUCKETS],
    /// Thread CPU time per dispatch (count, percentiles, dispatches with no work).
    pub cpu: CpuStats,
    /// `(monotonic ns at the start of the second, wakeups)`, oldest first.
    pub per_second: Vec<(u64, u64)>,
}

/// Start or stop counting. Starting clears earlier counts but keeps names.
pub fn set_wakeup_counting(on: bool) {
    if on {
        super::arming::reset();
        let mut ring = LONG.lock().unwrap();
        ring.rows.clear();
        ring.rows.reserve_exact(DISPATCHES);
        ring.next = 0;
        drop(ring);

        for slot in &TABLE {
            slot.total.store(0, Relaxed);
            slot.busy_ns.store(0, Relaxed);
            slot.cpu.reset();
            slot.handled
                .iter()
                .for_each(|bucket| bucket.store(0, Relaxed));
            slot.buckets
                .iter()
                .for_each(|bucket| bucket.store(0, Relaxed));
        }
    }

    ENABLED.store(on, Relaxed);
}

/// Name the source behind `token` for reports. The first name wins.
pub fn name_wakeup(token: u64, name: &'static str) {
    if let Some(slot) = find(token, true) {
        let _ = slot.name.set(name);
    }
}

fn find(token: u64, create: bool) -> Option<&'static Slot> {
    let start = (token.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as usize % (SLOTS - 1);

    for step in 0..SLOTS - 1 {
        let slot = &TABLE[1 + (start + step) % (SLOTS - 1)];

        match slot.state.load(Acquire) {
            READY if slot.key.load(Relaxed) == token => return Some(slot),
            FREE if create
                && slot
                    .state
                    .compare_exchange(FREE, CLAIMED, Acquire, Relaxed)
                    .is_ok() =>
            {
                slot.key.store(token, Relaxed);
                slot.state.store(READY, Release);
                return Some(slot);
            }

            FREE if !create => return None,
            _ => {}
        }
    }

    None
}

/// Tokens that differ from a named token only in their low 32 bits belong to its source,
/// unless they carry a name of their own.
fn named_family(token: u64) -> Option<&'static Slot> {
    let family = token & !0xFFFF_FFFF;
    let named = |slot: &&Slot| slot.name.get().is_some();

    (family != token && family != 0 && find(token, false).filter(named).is_none())
        .then(|| find(family, false))
        .flatten()
        .filter(named)
}

#[inline]
pub(super) fn record(token: Option<u64>) {
    if !ENABLED.load(Relaxed) {
        return;
    }

    let second = monotonic_ns() / SECOND;

    match token {
        Some(token) => named_family(token).or_else(|| find(token, true)),
        None => Some(&TABLE[0]),
    }
    .inspect(|slot| slot.add(second));
}

/// Clock readings at the start of a handler.
#[derive(Debug, Clone, Copy)]
pub struct Stamp {
    wall_ns: u64,
    cpu_ns: u64,
}

/// Start of a handler: wall and thread-CPU clocks when counting is on. Two clock reads at each
/// end and a few relaxed adds per wake, no ring writes.
#[inline]
pub fn handler_start() -> Option<Stamp> {
    ENABLED.load(Relaxed).then(|| {
        dispatch_cpu::begin();
        Stamp {
            wall_ns: monotonic_ns(),
            cpu_ns: thread_cpu_ns(),
        }
    })
}

/// Handlers at least this long are kept as intervals so CPU samples can be tied to a source.
const LONG_HANDLER_NS: u64 = 100_000;
const DISPATCHES: usize = 4096;

/// One handler run that took at least 100 µs.
#[derive(Debug, Clone, Copy)]
pub struct Dispatch {
    pub tid: u32,
    pub start_ns: u64,
    pub end_ns: u64,
    pub token: u64,
}

struct DispatchRing {
    rows: Vec<Dispatch>,
    next: usize,
}

static LONG: Mutex<DispatchRing> = Mutex::new(DispatchRing {
    rows: Vec::new(),
    next: 0,
});

/// Whether wakeup counting is on.
#[inline]
pub(super) fn counting() -> bool {
    ENABLED.load(Relaxed)
}

/// The most recent long handler runs, oldest first.
pub fn long_dispatches() -> Vec<Dispatch> {
    let ring = LONG.lock().unwrap();
    let (newer, older) = ring.rows.split_at(ring.next.min(ring.rows.len()));

    older.iter().chain(newer).copied().collect()
}

fn note_long(token: u64, start: u64, ns: u64) {
    let row = Dispatch {
        tid: crate::scheduling::thread_id() as u32,
        start_ns: start,
        end_ns: start + ns,
        token,
    };

    let mut ring = LONG.lock().unwrap();

    if ring.rows.len() < DISPATCHES {
        ring.rows.push(row);
    } else {
        let at = ring.next;
        ring.rows[at] = row;
        ring.next = (at + 1) % DISPATCHES;
    }
}

/// End of the handler `handler_start` timed for `token`.
#[inline]
pub fn handler_done(token: u64, start: Option<Stamp>) {
    let Some(start) = start else { return };
    let ns = monotonic_ns().saturating_sub(start.wall_ns);
    let cpu = thread_cpu_ns().saturating_sub(start.cpu_ns);

    if ns >= LONG_HANDLER_NS {
        note_long(token, start.wall_ns, ns);
    }

    named_family(token)
        .or_else(|| find(token, false))
        .inspect(|slot| {
            slot.handled(ns);
            slot.cpu.record(cpu, dispatch_cpu::worked());
        });
}

/// Counted sources with at least one wakeup, busiest first.
pub fn wakeup_sources() -> Vec<WakeupSource> {
    let now = monotonic_ns() / SECOND;
    let mut sources: Vec<_> = TABLE
        .iter()
        .enumerate()
        .filter(|(_, slot)| slot.total.load(Relaxed) != 0)
        .map(|(index, slot)| {
            let mut per_second: Vec<_> = slot
                .buckets
                .iter()
                .map(|bucket| bucket.load(Relaxed))
                .filter(|packed| {
                    packed & COUNT_MASK != 0
                        && now.saturating_sub(packed >> COUNT_BITS) < SECONDS as u64
                })
                .map(|packed| ((packed >> COUNT_BITS) * SECOND, packed & COUNT_MASK))
                .collect();
            per_second.sort_unstable();
            WakeupSource {
                name: slot.name.get().copied(),
                token: (index != 0).then(|| slot.key.load(Relaxed)),
                total: slot.total.load(Relaxed),
                busy_ns: slot.busy_ns.load(Relaxed),
                handled: std::array::from_fn(|bucket| slot.handled[bucket].load(Relaxed)),
                cpu: slot.cpu.summary(),
                per_second,
            }
        })
        .collect();

    sources.sort_by_key(|source| std::cmp::Reverse(source.total));

    sources
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handler_time_lands_in_a_log2_bucket_of_its_token() {
        assert!(handler_start().is_none() || ENABLED.load(Relaxed));
        set_wakeup_counting(true);
        record(Some(0x7e57));
        record(Some(0x7e57));

        for micros in [0, 3, 3_000_000] {
            let slot = find(0x7e57, false).unwrap();
            slot.handled(micros * 1000);
        }

        set_wakeup_counting(false);
        assert!(handler_start().is_none());
        let source = wakeup_sources()
            .into_iter()
            .find(|source| source.token == Some(0x7e57))
            .unwrap();
        assert_eq!(source.total, 2);
        assert_eq!(source.busy_ns, 3_000_003_000);
        // 0 µs, 3 µs (bucket 2: 2..4 µs) and 3 s (open-ended last bucket).
        assert_eq!((source.handled[0], source.handled[2]), (1, 1));
        assert_eq!(source.handled[HANDLER_BUCKETS - 1], 1);
    }

    #[test]
    fn a_named_token_counts_apart_from_its_named_family() {
        const FAMILY: u64 = 0x5a << 56;
        name_wakeup(FAMILY, "family");
        name_wakeup(FAMILY + 2, "member");
        let owner = |token| named_family(token).map(|slot| slot.key.load(Relaxed));
        assert_eq!(owner(FAMILY + 2), None);
        assert_eq!(owner(FAMILY + 5), Some(FAMILY));
    }
}
