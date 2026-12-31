//! An event source the worker can lose without ending: the system bus or the
//! netlink socket. A failure drops the source, logs once and schedules one
//! rebuild; failed rebuilds back off to a minute. A healthy source costs no
//! timer, so the worker still sleeps without polling.
use std::{io, time::Duration};

use super::clock::Moment;

pub(super) const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);

pub(super) struct Revive<T> {
    name: &'static str,
    source: Option<T>,
    /// When to rebuild, while broken.
    retry: Option<Moment>,
    first: Duration,
    wait: Duration,
}

impl<T> Revive<T> {
    /// Open `source` now; a failure is the first broken episode. `first` is the first wait.
    pub(super) fn open(
        name: &'static str,
        first: Duration,
        now: Moment,
        open: impl FnOnce() -> io::Result<T>,
    ) -> Self {
        let mut revive = Self {
            name,
            source: None,
            retry: None,
            first,
            wait: first,
        };
        match open() {
            Ok(source) => revive.source = Some(source),
            Err(error) => revive.failed(now, &error),
        }
        revive
    }

    pub(super) fn get(&self) -> Option<&T> {
        self.source.as_ref()
    }

    pub(super) fn get_mut(&mut self) -> Option<&mut T> {
        self.source.as_mut()
    }

    /// The source failed: drop it and rebuild after the current wait.
    pub(super) fn failed(&mut self, now: Moment, error: &io::Error) {
        if self.retry.is_none() {
            stilra_log::warn!(
                "zerotier",
                "{} lost: {error}; rebuilding it with backoff",
                self.name
            );
        }
        self.source = None;
        self.retry = Some(now + self.wait);
    }

    /// When the worker must wake to rebuild; None while healthy.
    pub(super) fn deadline(&self) -> Option<Moment> {
        self.retry
    }

    /// Rebuild a broken source once its wait is over. True when it came back.
    pub(super) fn revive(&mut self, now: Moment, open: impl FnOnce() -> io::Result<T>) -> bool {
        if self.retry.is_none_or(|at| now < at) {
            return false;
        }
        match open() {
            Ok(source) => {
                stilra_log::info!("zerotier", "{} restored", self.name);
                self.source = Some(source);
                self.retry = None;
                self.wait = self.first;
                true
            }
            Err(_) => {
                self.wait = (self.wait * 2).min(LONGEST);
                self.retry = Some(now + self.wait);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn broken() -> io::Result<u8> {
        Err(io::Error::other("no bus"))
    }

    #[test]
    fn a_healthy_source_never_wakes_the_worker() {
        let now = Moment::now();
        let mut source = Revive::open("bus", FIRST, now, || Ok(1u8));
        assert_eq!(source.get(), Some(&1));
        assert_eq!(source.deadline(), None);
        assert!(!source.revive(now + LONGEST, || Ok(2)));
        assert_eq!(source.get(), Some(&1));
    }

    #[test]
    fn a_failing_source_backs_off_to_a_minute_and_recovers() {
        let start = Moment::now();
        let mut source = Revive::open("bus", FIRST, start, broken);
        assert!(source.get().is_none());
        let mut waits = Vec::new();
        let mut now = start;
        for _ in 0..9 {
            let at = source.deadline().unwrap();
            assert!(!source.revive(at.checked_sub(Duration::from_millis(1)).unwrap(), || Ok(9)));
            waits.push(at.duration_since(now).as_secs());
            now = at;
            assert!(!source.revive(now, broken));
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60, 60]);

        let at = source.deadline().unwrap();
        assert!(source.revive(at, || Ok(3)));
        assert_eq!((source.get(), source.deadline()), (Some(&3), None));

        source.failed(at, &io::Error::other("lost again"));
        assert!(source.get_mut().is_none());
        assert_eq!(source.deadline(), Some(at + FIRST), "backoff restarts");
    }
}
