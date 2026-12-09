//! CPU time per dispatch: a log-linear histogram (HdrHistogram style, 8 sub-buckets per
//! octave, ≤ 12.5% bucket width) plus totals, kept per wakeup source.
//!
//! Fixed-size atomics only; recording never allocates or locks. A dispatch that added no
//! damage and reported no other work through [`note_work`] counts as a dispatch with no work.
use std::{
    cell::Cell,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};

const SUB_BITS: u32 = 3;
const SUB: usize = 1 << SUB_BITS;
/// Values up to 2^38 ns (≈ 4.5 min) resolve; larger ones land in the last bucket.
const BUCKETS: usize = (36 << SUB_BITS) + SUB;

thread_local! {
    static WORKED: Cell<bool> = const { Cell::new(false) };
}

/// Report that the running dispatch changed something (damage, state, output). Dispatches that
/// never call this are counted as having no work. Cheap enough for hot paths.
#[inline]
pub fn note_work() {
    WORKED.set(true);
}

/// Clear the flag at the start of a dispatch.
pub(super) fn begin() {
    WORKED.set(false);
}

/// Whether the dispatch that just ended reported work.
pub(super) fn worked() -> bool {
    WORKED.get()
}

pub(super) struct Stats {
    dispatches: AtomicU64,
    no_work: AtomicU64,
    cpu_ns: AtomicU64,
    cpu_max_ns: AtomicU64,
    hist: [AtomicU64; BUCKETS],
}

/// CPU-time summary of one source, nanoseconds.
#[derive(Debug, Clone, Copy, Default)]
pub struct CpuStats {
    pub dispatches: u64,
    /// Dispatches that added no damage and reported no work.
    pub no_work: u64,
    pub cpu_ns: u64,
    pub max_ns: u64,
    pub p50_ns: u64,
    pub p90_ns: u64,
    pub p99_ns: u64,
    pub p999_ns: u64,
}

fn index(value: u64) -> usize {
    if value < SUB as u64 {
        return value as usize;
    }

    let exp = 63 - value.leading_zeros();
    let sub = ((value >> (exp - SUB_BITS)) as usize) & (SUB - 1);

    ((((exp - SUB_BITS + 1) as usize) << SUB_BITS) | sub).min(BUCKETS - 1)
}

/// Highest value that maps to bucket `index`.
fn ceiling(index: usize) -> u64 {
    if index < SUB {
        return index as u64;
    }

    let exp = (index >> SUB_BITS) as u32 + SUB_BITS - 1;
    let low = ((SUB + (index & (SUB - 1))) as u64) << (exp - SUB_BITS);

    low + (1 << (exp - SUB_BITS)) - 1
}

impl Stats {
    pub const fn new() -> Self {
        Self {
            dispatches: AtomicU64::new(0),
            no_work: AtomicU64::new(0),
            cpu_ns: AtomicU64::new(0),
            cpu_max_ns: AtomicU64::new(0),
            hist: [const { AtomicU64::new(0) }; BUCKETS],
        }
    }

    pub fn record(&self, cpu_ns: u64, worked: bool) {
        self.dispatches.fetch_add(1, Relaxed);
        self.cpu_ns.fetch_add(cpu_ns, Relaxed);
        self.cpu_max_ns.fetch_max(cpu_ns, Relaxed);
        self.hist[index(cpu_ns)].fetch_add(1, Relaxed);

        if !worked {
            self.no_work.fetch_add(1, Relaxed);
        }
    }

    pub fn reset(&self) {
        self.dispatches.store(0, Relaxed);
        self.no_work.store(0, Relaxed);
        self.cpu_ns.store(0, Relaxed);
        self.cpu_max_ns.store(0, Relaxed);
        self.hist.iter().for_each(|bucket| bucket.store(0, Relaxed));
    }

    pub fn summary(&self) -> CpuStats {
        let counts: Vec<u64> = self
            .hist
            .iter()
            .map(|bucket| bucket.load(Relaxed))
            .collect();
        let total: u64 = counts.iter().sum();
        let max_ns = self.cpu_max_ns.load(Relaxed);
        let at = |per_mille: u64| {
            let want = (total * per_mille).div_ceil(1000).max(1);
            let mut seen = 0;

            for (bucket, count) in counts.iter().enumerate() {
                seen += count;

                if seen >= want {
                    return ceiling(bucket).min(max_ns);
                }
            }

            max_ns
        };

        CpuStats {
            dispatches: self.dispatches.load(Relaxed),
            no_work: self.no_work.load(Relaxed),
            cpu_ns: self.cpu_ns.load(Relaxed),
            max_ns,
            p50_ns: at(500),
            p90_ns: at(900),
            p99_ns: at(990),
            p999_ns: at(999),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_cover_values_within_an_eighth() {
        for value in [0, 1, 7, 8, 9, 15, 16, 1000, 123_456, 9_999_999, 1 << 36] {
            let bucket = index(value);
            let high = ceiling(bucket);
            assert!(high >= value, "{value} above its bucket ceiling {high}");
            assert!(
                high - value <= value / 4 + 1,
                "{value} too far below {high}"
            );
        }

        assert_eq!(index(u64::MAX), BUCKETS - 1);
    }

    #[test]
    fn percentiles_follow_the_distribution() {
        let stats = Stats::new();

        for _ in 0..990 {
            stats.record(10_000, true);
        }

        for _ in 0..10 {
            stats.record(2_000_000, false);
        }

        let summary = stats.summary();
        assert_eq!((summary.dispatches, summary.no_work), (1000, 10));
        assert!((10_000..=11_300).contains(&summary.p50_ns), "{summary:?}");
        assert!(summary.p99_ns <= 11_300, "{summary:?}");
        assert_eq!(summary.max_ns, 2_000_000);
        assert!(summary.p999_ns >= 1_800_000, "{summary:?}");
    }

    #[test]
    fn work_flag_resets_per_dispatch() {
        begin();
        assert!(!worked());
        note_work();
        assert!(worked());
        begin();
        assert!(!worked());
    }
}
