//! The display of one console session.

use super::{head::Head, seat::Seat};
use crate::state::State;
use std::{cell::RefCell, os::fd::AsFd};
use stilra_sys::event::{Poll, StallWatchdog, Timer};
use wm_backend_kms::{devices, left, monitors::Monitors};
use wm_kms::{plan::Plan, plan::Result};
use wm_kms_timing::wait::Wait;
use wm_scanout_model::color_restore::ColorRestore;

/// The display: the monitors and the input devices of the console this session has.
pub struct Session<'a> {
    pub(super) head: Head<'a>,
    /// The monitors beside it, in the order they were added.
    pub(super) others: Vec<Head<'a>>,
    pub(super) monitors: Monitors<'a>,
    pub(super) seat: Seat<'a>,
    pub(super) poll: &'a Poll,
    pub(super) wait: Wait,
    /// Wakes the loop for `wait`. The repaint timer belongs to frames, which move it.
    pub(super) retry: Timer,
    pub(super) connectors: wm_kms::connectors::Connectors,
}

impl<'a> Session<'a> {
    pub fn new(
        plan: Plan,
        devices: &'a RefCell<devices::Devices>,
        poll: &'a Poll,
        watchdog: &'a StallWatchdog,
    ) -> Result<Self> {
        let seat = Seat::new(devices, poll)?;
        let output = devices.borrow_mut().numbers(&[&plan])[0];
        let head = Head::new((plan, output), poll, watchdog)?;
        // Made in advance: it is needed when descriptors run out.
        let retry = Timer::registered(poll, left::TOKEN)?;
        poll.watch(head.plan.card.as_fd(), 6)?;

        Ok(Self {
            head,
            others: Vec::new(),
            monitors: Monitors::new(poll)?,
            seat,
            poll,
            wait: Wait::default(),
            retry,
            connectors: wm_kms::connectors::Connectors::watch(poll),
        })
    }

    pub(crate) fn inherit_link(&mut self) -> bool {
        let content = wm_kms::keeper::inherit(&mut self.head.plan);
        if content.is_some() {
            self.head.restore_color = ColorRestore::inherited();
        }

        content == Some(true)
    }

    pub(crate) fn profile_wait(&self, state: &State) -> Option<stilra_trace::profile::Span> {
        self.head.profile_wait(state)
    }

    /// Fills the KMS part of an HDR report from the device, read-only.
    pub(crate) fn report_facts(&self, facts: &mut wm_kms_api::report::Facts) {
        self.head.report_facts(facts);
    }

    pub fn presented(&self) -> bool {
        self.head.first_presented
    }
}
