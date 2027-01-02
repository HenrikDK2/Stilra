//! The display of one console session.

use super::seat::Seat;
use crate::state::State;
use std::{
    cell::RefCell,
    ops::{Deref, DerefMut},
};
use stilra_login::greeter::Ending;
use stilra_sys::event::{Poll, StallWatchdog};
use wm_backend_display::Display;
use wm_backend_display::handoff::Keeper;
use wm_backend_kms::devices;
use wm_core::config;
use wm_kms::{plan::Plan, plan::Result, plan::configured};
use wm_scanout_model::color_restore::ColorRestore;

/// The process that holds the card open between two sessions.
struct DisplayKeeper;

impl Keeper for DisplayKeeper {
    type Held = wm_kms::keeper::Held;

    fn prepare(plan: &Plan) -> std::io::Result<Self::Held> {
        wm_kms::keeper::prepare(plan)
    }

    fn confirm(held: Self::Held, id: u32, content: bool) -> std::io::Result<()> {
        held.confirm(id, content)
    }
}

/// The display: the monitors and the input devices of the console this session has.
pub struct Session<'a> {
    pub(super) display: Display<'a>,
    pub(super) seat: Seat<'a>,
    pub(super) connectors: wm_kms::connectors::Connectors,
}

impl<'a> Deref for Session<'a> {
    type Target = Display<'a>;

    #[inline]
    fn deref(&self) -> &Display<'a> {
        &self.display
    }
}

impl DerefMut for Session<'_> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.display
    }
}

impl<'a> Session<'a> {
    pub fn new(
        plan: Plan,
        devices: &'a RefCell<devices::Devices>,
        poll: &'a Poll,
        watchdog: &'a StallWatchdog,
    ) -> Result<Self> {
        let seat = Seat::new(devices, poll)?;
        let display = Display::new(plan, devices, poll, watchdog)?;

        let connectors = wm_kms::connectors::Connectors::watch(poll);

        Ok(Self {
            display,
            seat,
            connectors,
        })
    }

    pub(crate) fn inherit_link(&mut self) -> bool {
        let content = wm_kms::keeper::inherit(&mut self.head.plan);
        if content.is_some() {
            self.head.restore_color = ColorRestore::inherited();
        }

        content == Some(true)
    }

    /// The desktop takes over every monitor; [`Display::hand_off`] with the display keeper.
    pub(crate) fn handoff(&mut self, ending: Ending, state: &mut State) {
        self.display.hand_off::<DisplayKeeper>(ending, state);
    }

    /// Whether the monitor of `output` has a mode like `asked`. One that is off may have it.
    pub(crate) fn offers(
        &self,
        output: u32,
        asked: config::Mode,
    ) -> std::result::Result<(), String> {
        let Some(head) = self.head_of(output) else {
            return Ok(());
        };
        let plan = &head.plan;
        let connector = plan.card.connector(plan.connector);
        let modes = connector.map_err(|error| error.to_string())?.modes;

        match configured::matching(&modes, asked) {
            Some(_) => Ok(()),
            None => Err(format!("{} has no such mode", plan.name)),
        }
    }

    pub(crate) fn profile_wait(&self, state: &State) -> Option<stilra_trace::profile::Span> {
        self.head.profile_wait(state)
    }

    /// Fills the KMS part of an HDR report from the device, read-only.
    pub(crate) fn report_facts(&self, facts: &mut wm_kms_api::report::Facts) {
        self.head.report_facts(facts);
    }
}
