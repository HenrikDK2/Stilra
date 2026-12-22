//! Waits of a portal case: they serve the compositor, read the bus and watch the backends.

use super::{Backend, Desk};
use crate::{Compositor, Journey, activity::Activity, limits::Spent};
use std::{os::fd::AsFd, process::ExitStatus, time::Duration};

use stilra_dbus::{Kind, Message};
use stilra_sys::event::{Poll, wait_readable};

/// One output refresh at the harness default of 120 Hz.
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 120);

impl Desk {
    /// Reads the bus. Calls are refused as by a portal without that interface: a caller left
    /// without an answer blocks until its own timeout, such as WirePlumber asking for realtime
    /// priority (2 s for each of three calls).
    pub(super) fn pump(&mut self) {
        self.bus.flush().expect("flush the bus");
        let (calls, messages): (Vec<_>, Vec<_>) = self
            .bus
            .poll_read()
            .expect("read the private bus")
            .into_iter()
            .partition(|message| message.kind == Kind::Call);

        for call in calls {
            let refusal = call.error(
                "org.freedesktop.DBus.Error.UnknownInterface",
                "the stand-in portal serves no interfaces",
            );
            self.bus.send(refusal).expect("refuse a call");
        }

        self.inbox.extend(messages);
    }

    /// Removes and returns the first queued message `matches` accepts.
    pub fn take(&mut self, matches: impl Fn(&Message) -> bool) -> Option<Message> {
        let index = self.inbox.iter().position(matches)?;

        Some(self.inbox.remove(index))
    }

    /// Serves until the reply to `serial` arrives (method return or error).
    pub fn reply<C: Compositor>(&mut self, journey: &mut Journey<C>, serial: u32) -> Message {
        self.until_message(journey, &format!("the reply to call {serial}"), |m| {
            m.reply_serial == Some(serial)
        })
    }

    /// Serves until a message `matches` accepts arrives, and returns it.
    pub fn until_message<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        what: &str,
        matches: impl Fn(&Message) -> bool,
    ) -> Message {
        let mut found = None;
        self.until(journey, what, |_, desk| {
            found = desk.take(&matches);
            found.is_some()
        });

        found.expect("the matching message")
    }

    /// Serves the compositor and the bus until `ready` holds (inbox read before each
    /// check). The clock stands still while a backend or an app works, as in
    /// [`Journey::until`]. Fails after the wait limit of quiet time ([`crate::limits::wait`]) or when a backend exits.
    pub fn until<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        what: &str,
        mut ready: impl FnMut(&mut Journey<C>, &mut Self) -> bool,
    ) {
        let poll = Poll::new().expect("epoll");
        poll.watch(journey.wakeups(), 1)
            .expect("watch the compositor");
        poll.watch(self.bus.as_fd(), 2).expect("watch the bus");
        let mut spent = Spent::default();
        journey.advance(Duration::ZERO);

        loop {
            self.pump();

            if ready(journey, self) {
                return;
            }

            if let Some(backend) = self
                .backends
                .iter_mut()
                .find_map(|b| (!b.ends && matches!(b.child.try_wait(), Ok(Some(_)))).then_some(b))
            {
                panic!("waiting for {what}: backend exited: {}", backend.report());
            }

            if spent.expired() {
                let reports: Vec<_> = self.backends.iter_mut().map(Backend::report).collect();
                let shot = journey.shot("timeout");
                panic!(
                    "waiting for {what}: {spent}; last frame {}\n{}",
                    shot.display(),
                    reports.join("\n")
                );
            }

            let before = self.activity(journey);
            let woke = wait_readable(poll.as_fd(), FRAME).expect("wait for wakeups");
            let working = before.busy_since(&self.activity(journey));
            // Backends that are not Stilra's keep real time, so a round takes a real frame.
            let passed = if woke { Duration::ZERO } else { FRAME };

            if working {
                spent.working(passed);
                journey.advance(Duration::ZERO);
            } else {
                spent.quiet(passed);
                journey.advance(passed);
            }
        }
    }

    /// Runs a program beside the backends until it ends; its status and everything it printed.
    pub fn run<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        exe: &str,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> (ExitStatus, String) {
        self.spawn(journey, exe, args, env, None);
        let index = self.backends.len() - 1;
        self.backends[index].ends = true;
        let what = format!("{} to end", self.backends[index].name);
        let mut status = None;
        self.until(journey, &what, |_, desk| {
            status = desk.backends[index].child.try_wait().expect("poll it");
            status.is_some()
        });
        let text = self.log(index);
        self.backends.remove(index);

        (status.expect("the program ended"), text)
    }

    /// What the process trees of all backends and apps are doing now.
    fn activity<C: Compositor>(&self, journey: &Journey<C>) -> Activity {
        self.backends
            .iter()
            .map(|backend| Activity::of(backend.child.id()))
            .fold(journey.activity(), Activity::join)
    }

    /// Serves until a presented frame satisfies `ready`, and returns it.
    pub fn until_frame<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        what: &str,
        mut ready: impl FnMut(&crate::Frame) -> bool,
    ) -> crate::Frame {
        let mut found = None;
        self.until(journey, what, |journey, _| {
            let frame = journey.frame();
            let done = ready(&frame);
            found = done.then_some(frame);
            done
        });

        found.expect("the matching frame")
    }

    /// Runs `step`, then serves until `rect` differs from how it looked before by more
    /// than `tolerance` in some channel; returns the new frame.
    pub fn until_changed<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        what: &str,
        rect: crate::Rect,
        tolerance: u8,
        step: impl FnOnce(&mut Journey<C>),
    ) -> crate::Frame {
        let before = journey.frame();
        step(journey);
        self.until_frame(journey, what, |frame| {
            crate::frame::max_difference(&before, frame, rect) > tolerance
        })
    }
}
