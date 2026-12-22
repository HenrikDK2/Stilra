//! Leaving the display to another session and taking it back.
//!
//! The monitor can be unplugged or replaced while another console shows. The session then
//! has nothing to draw on, but it must not end: that would end every open program. It opens
//! its keyboards, so that a console switch still works, stays dark, and looks for an output
//! on every DRM uevent and every [`RETRY_NS`].

use super::{
    Options, Session, Start as _, devices::Devices, plan::Result, prepared::Prepared,
    start::PreparedPlanes,
};
use crate::{state::State, trace::Event};
use std::{
    cell::RefCell,
    os::fd::{AsFd, OwnedFd},
};
use stilra_sys::event::{Poll, StallWatchdog};
use stilra_sys_display::drm::Card;

#[cfg(feature = "unit-tests")]
#[path = "resume_tests.rs"]
mod tests;

/// The kernel can drop the uevent of a connector that a probe already saw.
const RETRY_NS: u64 = 1_000_000_000;

/// What a session that came back to the display still waits for.
#[derive(Default)]
pub(super) struct Wait {
    /// No output to show; the time of the next look for one.
    look_at: Option<u64>,
    /// No frame reached the screen since the resume.
    returning: bool,
}

impl Wait {
    pub(super) fn active(&self) -> bool {
        self.look_at.is_some()
    }

    pub(super) fn returning(&self) -> bool {
        self.returning
    }

    pub(super) fn presented(&mut self) {
        self.returning = false;
    }

    pub(super) fn look_now(&mut self) {
        if let Some(at) = &mut self.look_at {
            *at = 0;
        }
    }

    fn due(&self, now: impl FnOnce() -> u64) -> bool {
        self.look_at.is_some_and(|at| at <= now())
    }

    /// Returns when to look again.
    fn put_off(&mut self, now: u64) -> u64 {
        let at = now.saturating_add(RETRY_NS);
        self.look_at = Some(at);
        at
    }

    fn found(&mut self) {
        self.look_at = None;
        self.returning = true;
    }
}

/// Another session takes the display; its output is kept for [`resume`].
pub(super) fn leave(
    devices: &RefCell<Devices>,
    kms: &mut Option<Session<'_>>,
    state: &mut State,
    cooperative: bool,
) -> Result<()> {
    let Some(mut active) = kms.take() else {
        return Ok(());
    };

    active.pause(state, cooperative)?;
    devices.borrow_mut().last = Some(active.plan.clone());
    state.scanout = None;
    state.planes = None;
    Ok(())
}

/// Opens the session that draws on the returned display, or a dark one that waits for it.
pub(super) fn resume<'a>(
    (devices, poll, watchdog): (&'a RefCell<Devices>, &'a Poll, &'a StallWatchdog),
    options: &mut Options,
    state: &mut State,
    fd: OwnedFd,
) -> Result<Session<'a>> {
    use wm_profile_report::frames::gauges;

    gauges::request(gauges::RESUME);
    // The search for an output uses up its descriptor.
    let spare = fd.try_clone();
    let last = devices.borrow_mut().last.take();
    let found = devices.borrow().resume(options, fd).and_then(|plan| {
        let planes = PreparedPlanes::new(options, state.render.gpu.is_some(), &plan)?;
        Ok((Session::new(plan, devices, poll, watchdog)?, planes))
    });

    let error = match found {
        Ok((mut session, planes)) => {
            show(&mut session, options, state, planes);
            return Ok(session);
        }
        Err(error) => error,
    };

    let mut plan = last.ok_or(error).inspect(|plan| {
        stilra_log::warn!("kms", output = plan.name, "no display to resume; waiting");
    })?;
    plan.card = Card::from_file(spare?.into())?;
    plan.card.atomic()?;
    let mut session = Session::new(plan, devices, poll, watchdog)?;
    session.wait_for_output(state)?;
    // Without a first frame nothing else opens the keyboards.
    session.reconcile_inputs(state)?;
    Ok(session)
}

/// The rest of the state follows the output that `session` drives from now on.
fn show(session: &mut Session<'_>, options: &Options, state: &mut State, planes: PreparedPlanes) {
    let plan = &session.plan;
    let size = (plan.mode.hdisplay.into(), plan.mode.vdisplay.into());

    planes.install(state);
    state.display_replaced(size, plan.refresh_mhz());

    if plan.color.hdr.is_none() && state.render.output_color.take().is_some() {
        state.set_output_color(Default::default());
    }

    options.start_color(state, Some(plan), "kms");
    session.wait.found();
    state.display_returned();
    state.dirty.add(state.bounds());
    state.trace.push(Event::Number("kms-resume", state.seq));
}

/// Looks for what the session still misses: an output or input devices. Runs every pass of
/// the loop.
pub(crate) fn step(
    devices: Option<&RefCell<Devices>>,
    kms: &mut Option<Session<'_>>,
    options: &mut Options,
    state: &mut State,
) -> Result<()> {
    let (Some(devices), Some(session)) = (devices, kms) else {
        return Ok(());
    };

    session.retry_inputs(state)?;

    if !session.wait.due(stilra_sys::time::monotonic_ns) {
        return Ok(());
    }

    match session.replacement(devices, options, state) {
        Ok((prepared, planes)) => {
            stilra_log::info!("kms", output = prepared.plan.name, "display found");
            session.unwatch_connectors();
            session.install(prepared, state);
            show(session, options, state, planes);
        }
        Err(error) => {
            stilra_log::debug!("kms", "still no display: {error}");
            session.wait_for_output(state)?;
        }
    }

    Ok(())
}

impl Session<'_> {
    pub(super) fn waits_for_output(&self) -> bool {
        self.wait.active()
    }

    /// Goes dark until [`step`] finds an output.
    pub(super) fn wait_for_output(&mut self, state: &mut State) -> Result<()> {
        self.cancel_repaint()?;
        let at = self.wait.put_off(stilra_sys::time::monotonic_ns());
        super::power::watch_connectors(&mut self.uevents, self.poll);
        // The repaint timer only wakes the loop: no frame has a deadline here.
        self.timer.set_at(at)?;
        state.display_left();
        Ok(())
    }

    /// Everything a connected output needs, on the card this session has open.
    fn replacement(
        &self,
        devices: &RefCell<Devices>,
        options: &mut Options,
        state: &State,
    ) -> Result<(Prepared, PreparedPlanes)> {
        let card = self.plan.card.as_fd().try_clone_to_owned()?;
        let mut plan = devices.borrow().resume(options, card)?;
        plan.card = self.plan.card.clone();
        let planes = PreparedPlanes::new(options, state.render.gpu.is_some(), &plan)?;
        Ok((Prepared::new(plan)?, planes))
    }
}
