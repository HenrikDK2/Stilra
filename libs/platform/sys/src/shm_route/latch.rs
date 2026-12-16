//! Negative latches and counters of import failures.
use super::{Cause, Step, transient};
use std::collections::HashMap;

/// First wait after a transient failure; it doubles per failure.
pub const RETRY_NS: u64 = 250_000_000;
/// Longest wait between tries.
pub const RETRY_MAX_NS: u64 = 8_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Fails for good.
    Latched(Cause),
    /// Fails until `until`; the next wait is `backoff` times two.
    Waiting {
        until: u64,
        backoff: u64,
        cause: Cause,
    },
}

/// Per-device negative latches of the device-wide steps ([`Step::device_wide`]): once one
/// fails, imports skip the work, for good or until a backoff passes.
#[derive(Default)]
pub struct Latches {
    steps: HashMap<Step, State>,
}

impl Latches {
    /// The failure still in force at `now`, if any step is latched or waiting.
    pub fn blocked(&self, now: u64) -> Option<Cause> {
        self.steps.values().find_map(|state| match *state {
            State::Latched(cause) => Some(cause),
            State::Waiting { until, cause, .. } => (now < until).then_some(cause),
        })
    }

    /// Records `cause` at `now`. Transient errnos wait, doubling the wait; the rest
    /// latch. Returns the wait in nanoseconds, None when latched for good.
    pub fn failed(&mut self, cause: Cause, now: u64) -> Option<u64> {
        if !transient(cause.errno) {
            self.steps.insert(cause.step, State::Latched(cause));

            return None;
        }

        let backoff = match self.steps.get(&cause.step) {
            Some(State::Waiting { backoff, .. }) => next_backoff(*backoff),
            _ => RETRY_NS,
        };

        self.steps.insert(
            cause.step,
            State::Waiting {
                until: now.saturating_add(backoff),
                backoff,
                cause,
            },
        );

        Some(backoff)
    }

    /// An import went through every step: waits end. Permanent latches stay.
    pub fn succeeded(&mut self) {
        self.steps
            .retain(|_, state| matches!(state, State::Latched(_)));
    }
}

/// The wait after one more failure of a step last waited `backoff` for.
pub fn next_backoff(backoff: u64) -> u64 {
    backoff.saturating_mul(2).clamp(RETRY_NS, RETRY_MAX_NS)
}

/// Failures per (step, errno), and which classes were reported already.
#[derive(Default)]
pub struct Counters {
    counts: HashMap<Cause, u64>,
}

impl Counters {
    /// Counts one failure; true for the first of its class, which is logged once.
    pub fn record(&mut self, cause: Cause) -> bool {
        let count = self.counts.entry(cause).or_insert(0);
        *count += 1;

        *count == 1
    }

    pub fn count(&self, cause: Cause) -> u64 {
        self.counts.get(&cause).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALLOCATE_NOMEM: Cause = Cause {
        step: Step::Allocate,
        errno: 12,
    };
    const BIND_INVAL: Cause = Cause {
        step: Step::Bind,
        errno: 22,
    };

    #[test]
    fn transient_failures_back_off_and_double() {
        let mut latches = Latches::default();

        assert_eq!(latches.failed(ALLOCATE_NOMEM, 0), Some(RETRY_NS));
        assert_eq!(latches.blocked(RETRY_NS - 1), Some(ALLOCATE_NOMEM));
        assert_eq!(latches.blocked(RETRY_NS), None);
        assert_eq!(latches.failed(ALLOCATE_NOMEM, RETRY_NS), Some(2 * RETRY_NS));
        assert_eq!(latches.blocked(2 * RETRY_NS), Some(ALLOCATE_NOMEM));

        let mut last = 0;

        for _ in 0..20 {
            last = latches.failed(ALLOCATE_NOMEM, 0).unwrap();
        }

        assert_eq!(last, RETRY_MAX_NS);
    }

    #[test]
    fn permanent_failures_latch_until_nothing_changes() {
        let mut latches = Latches::default();

        assert_eq!(latches.failed(BIND_INVAL, 5), None);
        assert_eq!(latches.blocked(u64::MAX), Some(BIND_INVAL));
        latches.succeeded();
        assert_eq!(latches.blocked(u64::MAX), Some(BIND_INVAL));
    }

    #[test]
    fn success_ends_waits_and_restarts_the_backoff() {
        let mut latches = Latches::default();

        latches.failed(ALLOCATE_NOMEM, 0);
        latches.failed(ALLOCATE_NOMEM, 1);
        latches.succeeded();
        assert_eq!(latches.blocked(0), None);
        assert_eq!(latches.failed(ALLOCATE_NOMEM, 0), Some(RETRY_NS));
    }

    #[test]
    fn the_first_failure_of_a_class_is_reported_once() {
        let mut counters = Counters::default();

        assert!(counters.record(ALLOCATE_NOMEM));
        assert!(!counters.record(ALLOCATE_NOMEM));
        assert!(counters.record(BIND_INVAL));
        assert_eq!(counters.count(ALLOCATE_NOMEM), 2);
        assert_eq!(counters.count(Cause::NONE), 0);
    }
}
