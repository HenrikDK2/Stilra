//! Screen samples only at quiescence: no compositor wakeup pending and every app's
//! process tree asleep (see [`crate::activity`]), so a case never reads a frame an app
//! is still loading into. The one exception, [`Journey::frame_unsettled`], names its
//! reason and is allowlisted by `check-unsettled`.

use super::{Journey, wait_limit};
use crate::Frame;
use std::time::Duration;
use stilra_sys::event::wait_readable;
use stilra_wm_control::Compositor;

impl<C: Compositor> Journey<C> {
    /// Serves with the clock frozen until a frame of real time passes with no wakeup and
    /// no app thread running or using CPU. No virtual time passes. Panics, naming the
    /// threads still busy, when the apps never go quiet within three times
    /// the wait limit ([`crate::limits::wait`]) worth of frames.
    pub fn settle(&mut self) {
        // Each round counts a whole frame, as in `until`: no real-time read.
        let mut spent = Duration::ZERO;
        let limit = wait_limit();
        self.fixture.advance(Duration::ZERO);

        while !self.apps.is_empty() {
            let before = self.activity();
            let woke = wait_readable(self.fixture.wakeups(), self.frame).expect("wait for wakeups");
            self.fixture.advance(Duration::ZERO);
            let now = self.activity();

            if !woke && !before.busy_since(&now) {
                return;
            }

            self.busy = before.busy_threads(&now);
            spent += self.frame;
            assert!(
                spent < 3 * limit,
                "{}the apps never settled; still busy: {:?}",
                self.step,
                self.busy
            );
        }
    }

    /// The presented frame, sampled once the apps have settled ([`Self::settle`]).
    pub fn frame(&mut self) -> Frame {
        self.settle();
        self.fixture.frame()
    }

    /// The presented frame now, while apps may still be working: only for cases that
    /// check an unsettled state on purpose (motion steps, loading notices, what a first
    /// frame holds). `reason` says why; `check-unsettled` keeps callers allowlisted.
    pub fn frame_unsettled(&mut self, reason: &str) -> Frame {
        assert!(!reason.trim().is_empty(), "frame_unsettled needs a reason");
        self.fixture.frame()
    }

    /// Serves until a presented frame satisfies `ready` at quiescence, and returns it. A
    /// frame that matches while the apps still work is sampled again once they settle.
    pub fn until_frame(&mut self, what: &str, mut ready: impl FnMut(&Frame) -> bool) -> Frame {
        let mut found = None;
        self.until(what, |journey| {
            if !ready(&journey.fixture.frame()) {
                return false;
            }

            let frame = journey.frame();
            let done = ready(&frame);
            found = done.then_some(frame);
            done
        });

        found.expect("the matching frame")
    }

    /// [`Self::until_frame`] without the settle: for motion cases that must catch a
    /// frame while the app is still moving. `reason` as for [`Self::frame_unsettled`].
    pub fn until_frame_unsettled(
        &mut self,
        reason: &str,
        what: &str,
        mut ready: impl FnMut(&Frame) -> bool,
    ) -> Frame {
        let mut found = None;
        self.until(what, |journey| {
            let frame = journey.frame_unsettled(reason);
            let done = ready(&frame);
            found = done.then_some(frame);
            done
        });

        found.expect("the matching frame")
    }
}
