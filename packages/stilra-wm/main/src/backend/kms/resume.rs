//! Leaving the display to another session and taking it back.
//!
//! The monitor can be unplugged or replaced while another console shows. The session then
//! has nothing to draw on, but it must not end: that would end every open program. It opens
//! its keyboards, so that a console switch still works, stays dark, and looks for an output
//! on every DRM uevent and every [`wait::RETRY_NS`]. An output that refuses its first frame gets
//! ever later attempts, up to [`wait::REFUSED_NS`] apart, and so does a display that no session
//! can be opened on at all.

use super::{
    Options, Session, Start as _,
    devices::Devices,
    plan::{ModeUnavailable, Result},
    prepared::Prepared,
    start::PreparedPlanes,
};
use crate::{state::State, trace::Event};
use std::{
    cell::RefCell,
    io,
    os::fd::{AsFd, OwnedFd},
};
use stilra_sys::event::{Poll, StallWatchdog};
use stilra_sys_display::drm::Card;

mod left;
mod wait;
pub(super) use left::Left;
pub(super) use wait::Wait;

#[cfg(feature = "unit-tests")]
mod tests;

/// Wakeup of [`Session::arm_retry`].
pub(super) const TOKEN: u64 = (1 << 55) + 7;

/// Another session takes the display; its output is kept for [`resume`].
pub(super) fn leave(
    (devices, poll): (&RefCell<Devices>, &Poll),
    kms: &mut Option<Session<'_>>,
    state: &mut State,
    cooperative: bool,
) -> Result<()> {
    let Some(mut active) = kms.take() else {
        if let Some(last) = &mut devices.borrow_mut().last {
            last.revoke()?;
        }
        return Ok(());
    };

    active.pause(state, cooperative)?;
    let plan = active.plan.clone();
    // The descriptors it closes leave room for the timer.
    drop(active);
    devices.borrow_mut().last = Some(Left::new(plan, poll));
    state.direct.scanout = None;
    state.direct.planes = None;
    Ok(())
}

/// Runs `discover`, and without `--mode` again when the monitor that is connected now lacks
/// that mode: at startup the refusal reaches the user, here it would leave the screen dark.
fn on_any_mode<T>(
    options: &mut Options,
    mut discover: impl FnMut(&Options) -> Result<T>,
) -> Result<T> {
    match discover(options) {
        Err(error) if error.is::<ModeUnavailable>() => {
            let asked = options.mode.take();
            let found = discover(options);

            if found.is_ok() {
                stilra_log::warn!(
                    "kms",
                    mode = asked,
                    "the display lacks the mode; using its own"
                );
            }

            options.mode = asked;
            found
        }
        found => found,
    }
}

/// logind gave the card back. A session that cannot be opened on it yet is tried again by
/// [`step`]: ending here would end every open program.
pub(super) fn resume<'a>(
    parts: (&'a RefCell<Devices>, &'a Poll, &'a StallWatchdog),
    kms: &mut Option<Session<'a>>,
    options: &mut Options,
    state: &mut State,
    card: OwnedFd,
) -> Result<()> {
    use wm_profile_report::frames::gauges;

    gauges::request(gauges::RESUME);
    let opened = open(parts, options, state, &card);
    let mut devices = parts.0.borrow_mut();

    match (opened, &mut devices.last) {
        (Ok(session), last) => {
            *last = None;
            *kms = Some(session);
            Ok(())
        }
        (Err(error), Some(last)) => last.put_off(card, error),
        (Err(error), None) => Err(error),
    }
}

/// Opens the session that draws on the returned display, or a dark one that waits for it.
fn open<'a>(
    (devices, poll, watchdog): (&'a RefCell<Devices>, &'a Poll, &'a StallWatchdog),
    options: &mut Options,
    state: &mut State,
    card: &OwnedFd,
) -> Result<Session<'a>> {
    let output = on_any_mode(options, |options| {
        devices.borrow().resume(options, card.try_clone()?)
    });
    let found = output.and_then(|plan| {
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

    let last = devices.borrow().last.as_ref().map(|last| last.plan.clone());
    let mut plan = last.ok_or(error)?;
    let name = plan.name.clone();
    plan.card = Card::from_file(card.try_clone()?.into())?;
    plan.card.atomic()?;
    let mut session = Session::new(plan, devices, poll, watchdog)?;
    session.wait_for_output(state)?;
    // Without a first frame nothing else opens the keyboards.
    session.reconcile_inputs(state)?;
    stilra_log::warn!("kms", output = name, "no display to resume; waiting");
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
    state
        .trace
        .push(Event::Number("kms-resume", state.clock.seq));
}

/// Looks for what the session still misses: an output, input devices or the session itself.
/// Runs every pass of the loop.
pub(crate) fn step<'a>(
    (devices, poll, watchdog): (
        Option<&'a RefCell<Devices>>,
        &'a Poll,
        Option<&'a StallWatchdog>,
    ),
    kms: &mut Option<Session<'a>>,
    options: &mut Options,
    state: &mut State,
) -> Result<()> {
    let (Some(devices), Some(watchdog)) = (devices, watchdog) else {
        return Ok(());
    };
    let Some(session) = kms else {
        let mut held = devices.borrow_mut();
        let due = held.last.as_mut().and_then(Left::take_due);
        drop(held);
        return match due {
            Some(card) => resume((devices, poll, watchdog), kms, options, state, card),
            None => Ok(()),
        };
    };

    if session.wait.take_inputs(stilra_sys::time::monotonic_ns) {
        session.reconcile_inputs(state)?;
    }

    if !session.wait.due(stilra_sys::time::monotonic_ns) {
        return Ok(session.arm_retry()?);
    }

    match session.replacement(devices, options, state) {
        Ok((prepared, planes)) => {
            if session.wait.refusals == 0 {
                stilra_log::info!("kms", output = prepared.plan.name, "display found");
            }
            session.unwatch_connectors();
            session.install(prepared, state);
            show(session, options, state, planes);
        }
        Err(error) => {
            stilra_log::debug!("kms", "still no display: {error}");
            session.wait_for_output(state)?;
        }
    }

    Ok(session.arm_retry()?)
}

impl Session<'_> {
    pub(super) fn waits_for_output(&self) -> bool {
        self.wait.active()
    }

    /// Goes dark until [`step`] finds an output.
    pub(super) fn wait_for_output(&mut self, state: &mut State) -> Result<()> {
        self.wait.put_off(stilra_sys::time::monotonic_ns());
        self.go_dark(state)
    }

    /// Whatever keeps the first frame off the returned display is tried again later; any
    /// other failed frame ends the session.
    pub(super) fn settle_frame(&mut self, drawn: Result<()>, state: &mut State) -> Result<()> {
        let level = self.wait.warn_level();
        let forgiven = self.wait.forgive(drawn, stilra_sys::time::monotonic_ns)?;

        if let Some(error) = forgiven {
            stilra_log::event!(
                level,
                "kms",
                "the returned display refused its first frame: {error}"
            );
            self.go_dark(state)?;
        }

        Ok(())
    }

    fn go_dark(&mut self, state: &mut State) -> Result<()> {
        self.cancel_repaint()?;
        self.arm_retry()?;
        super::power::watch_connectors(&mut self.uevents, self.poll);
        state.display_left();
        Ok(())
    }

    /// Wakes the loop for the next look; [`step`] then runs in that pass.
    pub(super) fn arm_retry(&mut self) -> io::Result<()> {
        match self.wait.rearm() {
            Some(at) => self.retry.set_at(at),
            None => Ok(()),
        }
    }

    pub(super) fn retry_fired(&mut self) -> io::Result<()> {
        self.retry.expired().map(drop)
    }

    /// Everything a connected output needs, on the card this session has open.
    fn replacement(
        &self,
        devices: &RefCell<Devices>,
        options: &mut Options,
        state: &State,
    ) -> Result<(Prepared, PreparedPlanes)> {
        let mut plan = on_any_mode(options, |options| {
            let card = self.plan.card.as_fd().try_clone_to_owned()?;
            devices.borrow().resume(options, card)
        })?;
        plan.card = self.plan.card.clone();
        let planes = PreparedPlanes::new(options, state.render.gpu.is_some(), &plan)?;
        Ok((Prepared::new(plan)?, planes))
    }
}
