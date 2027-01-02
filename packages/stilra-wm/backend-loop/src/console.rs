//! The display session of the console: made at start, left and resumed with it.

use crate::{SeatHost, resume, session::Session};
use std::{cell::RefCell, os::fd::AsFd};
use stilra_sys::event::{Poll, StallWatchdog};
use wm_backend_kms::devices::{Change, Devices, TOKEN, changes};
use wm_kms_plan::plan::Options;
use wm_kms_plan::plan::{Plan, Result};
use wm_state::State;

pub fn start<'a, H: SeatHost>(
    plan: Option<Plan>,
    devices: Option<&'a RefCell<Devices>>,
    poll: &'a Poll,
    watchdog: Option<&'a StallWatchdog>,
) -> Result<Option<Session<'a, H>>> {
    let Some(devices) = devices else {
        return Ok(None);
    };

    poll.watch(devices.borrow().seat.as_fd(), TOKEN)?;
    let plan = plan.ok_or("missing output plan")?;
    let watchdog = watchdog.ok_or("missing display watchdog")?;
    Ok(Some(Session::new(plan, devices, poll, watchdog)?))
}

pub fn dispatch<'a, H: SeatHost>(
    devices: &'a RefCell<Devices>,
    kms: &mut Option<Session<'a, H>>,
    options: &mut Options,
    poll: &'a Poll,
    watchdog: &'a StallWatchdog,
    state: &mut State,
) -> Result<()> {
    changes(devices, |change| {
        match change {
            Change::Pause { cooperative } => {
                resume::leave((devices, poll), kms, state, cooperative)?;
            }
            Change::RemoveInput(id) => {
                if let Some(active) = kms {
                    active.pause_input(id, state);
                }
            }
            Change::Resume(fd) => {
                // A lease that comes back twice starts over.
                resume::leave((devices, poll), kms, state, false)?;
                resume::resume((devices, poll, watchdog), kms, options, state, fd)?;
            }
            Change::RefreshInputs => {
                if let Some(active) = kms {
                    active.reconcile_inputs(state)?;
                }
            }
        }

        Ok(())
    })
}
