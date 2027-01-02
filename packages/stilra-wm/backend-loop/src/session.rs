//! The display of one console session.
use crate::SeatHost;

use crate::seat::Seat;
use std::{
    cell::RefCell,
    io,
    ops::{Deref, DerefMut},
};
use stilra_sys::event::{Poll, StallWatchdog};
use wm_backend_display::Display;
use wm_backend_kms::devices;
use wm_kms_plan::{plan::Plan, plan::Result, plan::configured};
use wm_settings::config;
use wm_state::State;
/// The display: the monitors and the input devices of the console this session has.
pub struct Session<'a, H: SeatHost> {
    pub display: Display<'a>,
    pub seat: Seat<'a, H>,
    pub connectors: H::Connectors,
}

impl<'a, H: SeatHost> Deref for Session<'a, H> {
    type Target = Display<'a>;

    #[inline]
    fn deref(&self) -> &Display<'a> {
        &self.display
    }
}

impl<H: SeatHost> DerefMut for Session<'_, H> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.display
    }
}

impl<'a, H: SeatHost> Session<'a, H> {
    pub fn new(
        plan: Plan,
        devices: &'a RefCell<devices::Devices>,
        poll: &'a Poll,
        watchdog: &'a StallWatchdog,
    ) -> Result<Self> {
        let seat = Seat::new(devices, poll)?;
        let display = Display::new(plan, devices, poll, watchdog)?;

        let connectors = H::watch_connectors(poll);

        Ok(Self {
            display,
            seat,
            connectors,
        })
    }

    /// Whether the monitor of `output` has a mode like `asked`. One that is off may have it.
    pub fn offers(&self, output: u32, asked: config::Mode) -> io::Result<()> {
        let Some(head) = self.head_of(output) else {
            return Ok(());
        };
        let plan = &head.plan;
        let connector = plan.card.connector(plan.connector);
        let modes = connector?.modes;

        match configured::matching(&modes, asked) {
            Some(_) => Ok(()),
            None => Err(io::Error::other(format!("{} has no such mode", plan.name))),
        }
    }

    pub fn profile_wait(&self, state: &State) -> Option<stilra_trace::profile::Span> {
        self.head.profile_wait(state)
    }

    /// Fills the KMS part of an HDR report from the device, read-only.
    pub fn report_facts(&self, facts: &mut wm_kms_api::report::Facts) {
        self.head.report_facts(facts);
    }
}
