//! The display of one console session: its monitors, the frames they leave and the wait for
//! one to return. `wm/main` adds the input devices and what needs the whole compositor.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
use std::{cell::RefCell, io, os::fd::AsFd};
use stilra_sys::event::{Poll, StallWatchdog, Timer};
use wm_backend_kms::{devices::Devices, head::Head, left, monitors::Monitors};
use wm_kms_plan::plan::{Plan, Result};
use wm_kms_timing::wait::Wait;
use wm_render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use wm_state::State;

pub mod events;
pub mod handoff;
pub mod hdr_auto;
pub mod hdr_switch;
mod monitors;
pub mod start;
pub mod startup;
mod unlit;

pub use unlit::display_unlit;

/// The monitors of the console this session has.
pub struct Display<'a> {
    pub head: Head<'a>,
    /// The monitors beside it, in the order they were added.
    pub others: Vec<Head<'a>>,
    pub monitors: Monitors<'a>,
    pub poll: &'a Poll,
    pub wait: Wait,
    /// Wakes the loop for `wait`. The repaint timer belongs to frames, which move it.
    pub retry: Timer,
}

impl<'a> Display<'a> {
    pub fn new(
        plan: Plan,
        devices: &'a RefCell<Devices>,
        poll: &'a Poll,
        watchdog: &'a StallWatchdog,
    ) -> Result<Self> {
        let output = devices.borrow_mut().numbers(&[&plan])[0];
        let head = Head::new((plan, output), poll, watchdog)?;
        // Made in advance: it is needed when descriptors run out.
        let retry = Timer::registered(poll, left::TOKEN)?;
        poll.watch(head.plan.card.as_fd(), 6)?;

        Ok(Self {
            head,
            others: Vec::new(),
            monitors: Monitors::new(poll)?,
            poll,
            wait: Wait::default(),
            retry,
        })
    }

    pub fn presented(&self) -> bool {
        self.head.first_presented
    }

    pub fn waits_for_output(&self) -> bool {
        self.wait.active()
    }

    /// Goes dark until a later look finds an output.
    pub fn wait_for_output(&mut self, state: &mut State) -> Result<()> {
        self.wait.put_off(stilra_sys::time::monotonic_ns());
        self.go_dark(state)
    }

    pub fn go_dark(&mut self, state: &mut State) -> Result<()> {
        // What asked for a look before would cut the wait short.
        self.monitors.forget_look();
        self.head.cancel_repaint()?;
        self.arm_retry()?;
        state.display_left();
        Ok(())
    }

    /// Wakes the loop for the next look, which then runs in that pass.
    pub fn arm_retry(&mut self) -> io::Result<()> {
        match self.wait.rearm() {
            Some(at) => self.retry.set_at(at),
            None => Ok(()),
        }
    }

    pub fn retry_fired(&mut self) -> io::Result<()> {
        self.retry.expired().map(drop)
    }
}

/// Runs `timer` if a repaint of the old mode is armed.
pub fn disarm(deadline: Option<u64>, timer: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    if deadline.is_some() {
        timer()?;
    }

    Ok(())
}

/// A head about to be replaced must not repaint.
pub fn disarm_for_replacement(head: &Head<'_>) -> Result<()> {
    disarm(head.pace.deadline, || head.pace.timer.set_at(0))?;
    Ok(())
}
