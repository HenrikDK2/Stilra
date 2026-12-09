//! Which source line arms timers, and how often: wakeups name their timer, this names who set it.
//!
//! `Timer::set`/`set_at` are `#[track_caller]`; while wakeup counting is on, each call bumps a
//! slot keyed by the caller's `Location`. Fixed-size, lock-free, no allocation.
use std::{
    panic::Location,
    sync::atomic::{
        AtomicPtr, AtomicU64,
        Ordering::{AcqRel, Acquire, Relaxed},
    },
};

const SITES: usize = 96;

struct Site {
    location: AtomicPtr<Location<'static>>,
    token: AtomicU64,
    arms: AtomicU64,
    total_delay_ns: AtomicU64,
    min_delay_ns: AtomicU64,
}

const fn empty() -> Site {
    Site {
        location: AtomicPtr::new(std::ptr::null_mut()),
        token: AtomicU64::new(0),
        arms: AtomicU64::new(0),
        total_delay_ns: AtomicU64::new(0),
        min_delay_ns: AtomicU64::new(u64::MAX),
    }
}

static TABLE: [Site; SITES] = [const { empty() }; SITES];

/// One arming call site.
#[derive(Debug, Clone)]
pub struct ArmSite {
    pub file: &'static str,
    pub line: u32,
    /// Epoll token of the timer, 0 when it was never watched.
    pub token: u64,
    pub arms: u64,
    pub total_delay_ns: u64,
    pub min_delay_ns: u64,
}

#[inline]
pub(super) fn record(location: &'static Location<'static>, delay_ns: u64, token: u64) {
    if !super::wakeups::counting() {
        return;
    }

    let mine = std::ptr::from_ref(location).cast_mut();

    for site in &TABLE {
        let mut seen = site.location.load(Acquire);

        if seen.is_null() {
            seen = match site.location.compare_exchange(seen, mine, AcqRel, Acquire) {
                Ok(_) => {
                    site.token.store(token, Relaxed);
                    mine
                }
                Err(current) => current,
            };
        }

        if seen == mine && site.token.load(Relaxed) == token {
            site.arms.fetch_add(1, Relaxed);
            site.total_delay_ns.fetch_add(delay_ns, Relaxed);
            site.min_delay_ns.fetch_min(delay_ns, Relaxed);
            return;
        }
    }
}

/// Clear counts (slots and their call sites stay).
pub(super) fn reset() {
    for site in &TABLE {
        site.arms.store(0, Relaxed);
        site.total_delay_ns.store(0, Relaxed);
        site.min_delay_ns.store(u64::MAX, Relaxed);
    }
}

/// Call sites that armed at least one timer since counting started, busiest first.
pub fn arm_sites() -> Vec<ArmSite> {
    let mut sites: Vec<_> = TABLE
        .iter()
        .filter_map(|site| {
            let location = site.location.load(Acquire);
            let arms = site.arms.load(Relaxed);

            if location.is_null() || arms == 0 {
                return None;
            }

            // SAFETY: non-null pointers in the table come from `&'static Location` values.
            let location = unsafe { &*location };

            Some(ArmSite {
                file: location.file(),
                line: location.line(),
                token: site.token.load(Relaxed),
                arms,
                total_delay_ns: site.total_delay_ns.load(Relaxed),
                min_delay_ns: site.min_delay_ns.load(Relaxed),
            })
        })
        .collect();
    sites.sort_by_key(|site| std::cmp::Reverse(site.arms));

    sites
}
