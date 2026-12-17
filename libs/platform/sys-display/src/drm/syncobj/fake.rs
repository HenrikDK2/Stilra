//! A timeline with no device (feature `fake-timeline`, tests only).
//!
//! [`Timeline::fake`] answers every call like the kernel does, from memory: points signal
//! when the code under test signals them or when the test plays the GPU with
//! [`Fake::complete`], waits wake through real eventfds, and the order of the signals the
//! code made is kept for assertions ([`Fake::log`]). Nothing here touches a render node.
use super::{Backend, PointState, Timeline};
use std::collections::BTreeMap;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use stilra_sys::{event::Poll, eventfd::EventFd};

/// One signal request the code under test made, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// `Timeline::signal`: from the CPU, at once.
    Cpu(u64),
    /// `Timeline::signal_with`: when the sync_file it was given signals.
    Fenced(u64),
}

#[derive(Default)]
struct Inner {
    /// Highest signaled point.
    signaled: u64,
    /// Fences the test submitted for a point (what a GPU submission would leave).
    submitted: BTreeMap<u64, EventFd>,
    /// Points waiting for the fence they were signaled with.
    fenced: Vec<u64>,
    /// Waits registered by `watch_point`.
    wakes: Vec<(u64, EventFd)>,
    log: Vec<Signal>,
    /// Signal requests fail with this errno while set.
    refuse: Option<i32>,
}

/// The state both the timeline and the test's [`Fake`] handle share.
#[derive(Default)]
pub struct State(Mutex<Inner>);

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn signaled(&self, point: u64) -> bool {
        self.lock().signaled >= point
    }

    pub(super) fn state(&self, point: u64) -> io::Result<PointState> {
        let inner = self.lock();

        if inner.signaled >= point {
            return Ok(PointState::Signaled);
        }

        // Like the kernel: the first fence at or after the point stands for it.
        match inner.submitted.range(point..).next() {
            Some((_, fence)) => Ok(PointState::Pending(fence.try_clone()?.into_fd())),
            None => Ok(PointState::Unsubmitted),
        }
    }

    pub(super) fn watch(&self, point: u64, poll: &Poll, token: u64) -> io::Result<OwnedFd> {
        let wake = EventFd::new(0, false)?;
        poll.watch(wake.as_fd(), token)?;

        let mut inner = self.lock();

        if inner.signaled >= point {
            wake.signal(1)?;
        } else {
            inner.wakes.push((point, wake.try_clone()?));
        }

        Ok(wake.into_fd())
    }

    pub(super) fn signal(&self, point: u64) -> io::Result<()> {
        let mut inner = self.lock();

        if let Some(errno) = inner.refuse {
            return Err(io::Error::from_raw_os_error(errno));
        }

        inner.log.push(Signal::Cpu(point));
        inner.raise(point)
    }

    pub(super) fn signal_with(&self, point: u64, _fence: BorrowedFd<'_>) -> io::Result<()> {
        let mut inner = self.lock();

        if let Some(errno) = inner.refuse {
            return Err(io::Error::from_raw_os_error(errno));
        }

        inner.log.push(Signal::Fenced(point));
        inner.fenced.push(point);

        Ok(())
    }
}

impl Inner {
    /// Signals every point up to `point` and wakes the waits it satisfies.
    fn raise(&mut self, point: u64) -> io::Result<()> {
        self.signaled = self.signaled.max(point);
        self.submitted.retain(|at, fence| {
            let done = *at <= self.signaled;

            if done {
                let _ = fence.signal(1);
            }

            !done
        });

        let signaled = self.signaled;
        let mut result = Ok(());

        self.wakes.retain(|(at, wake)| {
            let done = *at <= signaled;

            if done && let Err(error) = wake.signal(1) {
                result = Err(error);
            }

            !done
        });

        result
    }
}

/// The test's handle on a fake timeline.
#[derive(Clone)]
pub struct Fake(Arc<State>);

impl Timeline {
    /// A timeline with no submitted point, and the handle that plays the GPU for it.
    pub fn fake() -> (Self, Fake) {
        let state = Arc::new(State::default());

        (
            Self {
                backend: Backend::Fake(state.clone()),
            },
            Fake(state),
        )
    }
}

impl Fake {
    /// A GPU submission leaves a pending fence for `point`: `Timeline::state` reports it.
    pub fn submit(&self, point: u64) {
        let mut inner = self.0.lock();

        if inner.signaled < point
            && let Ok(fence) = EventFd::new(0, false)
        {
            inner.submitted.insert(point, fence);
        }
    }

    /// The GPU finished: `point` and every earlier one signals, and so does every point that
    /// was signaled with a fence (`Timeline::signal_with`) up to it.
    pub fn complete(&self, point: u64) {
        let mut inner = self.0.lock();
        let mut upto = point;

        inner.fenced.retain(|at| {
            let done = *at <= point;

            if done {
                upto = upto.max(*at);
            }

            !done
        });

        let _ = inner.raise(upto);
    }

    /// The GPU finished everything that was signaled with a fence.
    pub fn finish_fences(&self) {
        self.complete(u64::MAX >> 1);
    }

    /// Makes `signal` and `signal_with` fail with `errno` (a refused signal); `None` ends it.
    pub fn refuse(&self, errno: Option<i32>) {
        self.0.lock().refuse = errno;
    }

    /// The highest signaled point.
    pub fn signaled(&self) -> u64 {
        self.0.lock().signaled
    }

    /// The signal requests made so far, oldest first.
    pub fn log(&self) -> Vec<Signal> {
        self.0.lock().log.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(timeline: &Timeline, point: u64) -> bool {
        matches!(timeline.state(point), Ok(PointState::Pending(_)))
    }

    #[test]
    fn points_move_from_unsubmitted_to_pending_to_signaled() {
        let (timeline, fake) = Timeline::fake();

        assert!(matches!(timeline.state(1), Ok(PointState::Unsubmitted)));
        fake.submit(1);
        assert!(pending(&timeline, 1));
        assert!(!timeline.signaled(1).unwrap());

        fake.complete(1);
        assert!(timeline.signaled(1).unwrap());
        assert!(matches!(timeline.state(1), Ok(PointState::Signaled)));
    }

    #[test]
    fn a_cpu_signal_covers_earlier_points_and_is_logged_in_order() {
        let (timeline, fake) = Timeline::fake();

        timeline.signal(5).unwrap();
        timeline.signal(3).unwrap();

        assert_eq!(fake.signaled(), 5);
        assert_eq!(fake.log(), [Signal::Cpu(5), Signal::Cpu(3)]);
        assert!(timeline.signaled(4).unwrap());
    }

    #[test]
    fn a_fenced_signal_waits_for_the_gpu() {
        let (timeline, fake) = Timeline::fake();
        let fence = EventFd::new(0, false).unwrap();

        timeline.signal_with(2, fence.as_fd()).unwrap();
        assert!(!timeline.signaled(2).unwrap());
        assert_eq!(fake.log(), [Signal::Fenced(2)]);

        fake.finish_fences();
        assert!(timeline.signaled(2).unwrap());
    }

    #[test]
    fn a_refused_signal_fails_and_leaves_the_point_unsignaled() {
        let (timeline, fake) = Timeline::fake();

        fake.refuse(Some(22));
        assert_eq!(timeline.signal(1).unwrap_err().raw_os_error(), Some(22));
        assert!(!timeline.signaled(1).unwrap());
        assert!(fake.log().is_empty());

        fake.refuse(None);
        timeline.signal(1).unwrap();
        assert!(timeline.signaled(1).unwrap());
    }
}
