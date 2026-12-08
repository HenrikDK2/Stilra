//! Per-source wakeup counters for profiled event loops.
//!
//! Counting is off until [`set_wakeup_counting`]; then every epoll wakeup bumps a total and a
//! per-second bucket for its token. State is fixed-size and never allocates on the hot path.
use std::sync::{
    OnceLock,
    atomic::{
        AtomicBool, AtomicU8, AtomicU64,
        Ordering::{Acquire, Relaxed, Release},
    },
};

use crate::time::monotonic_ns;

const SLOTS: usize = 64;
const SECONDS: usize = 32;
const COUNT_BITS: u32 = 24;
const COUNT_MASK: u64 = (1 << COUNT_BITS) - 1;
const SECOND: u64 = 1_000_000_000;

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
}

impl Slot {
    const fn new() -> Self {
        Self {
            state: AtomicU8::new(FREE),
            key: AtomicU64::new(0),
            total: AtomicU64::new(0),
            name: OnceLock::new(),
            buckets: [const { AtomicU64::new(0) }; SECONDS],
        }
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
    /// `(monotonic ns at the start of the second, wakeups)`, oldest first.
    pub per_second: Vec<(u64, u64)>,
}

/// Start or stop counting. Starting clears earlier counts but keeps names.
pub fn set_wakeup_counting(on: bool) {
    if on {
        for slot in &TABLE {
            slot.total.store(0, Relaxed);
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

/// Tokens that differ from a named token only in their low 32 bits belong to its source.
fn named_family(token: u64) -> Option<&'static Slot> {
    let family = token & !0xFFFF_FFFF;

    (family != token && family != 0)
        .then(|| find(family, false))
        .flatten()
        .filter(|slot| slot.name.get().is_some())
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
    fn counts_named_family_tokens_only_while_enabled() {
        set_wakeup_counting(false);
        record(Some(7 << 32));
        assert!(wakeup_sources().is_empty());

        set_wakeup_counting(true);
        name_wakeup(7 << 32, "test source");
        record(Some(7 << 32));
        record(Some((7 << 32) | 5));
        record(None);
        let sources = wakeup_sources();
        set_wakeup_counting(false);
        let named = sources
            .iter()
            .find(|s| s.name == Some("test source"))
            .unwrap();
        assert_eq!(named.total, 2);
        assert_eq!(sources.iter().find(|s| s.token.is_none()).unwrap().total, 1);
    }
}
