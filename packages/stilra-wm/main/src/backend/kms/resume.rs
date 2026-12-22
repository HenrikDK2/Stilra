//! Leaving the display to another session and taking it back.
//!
//! The monitor can be unplugged or replaced while another console shows. The session then
//! has nothing to draw on, but it must not end: that would end every open program. It opens
//! its keyboards, so that a console switch still works, stays dark, and looks for an output
//! on every DRM uevent and every [`RETRY_NS`]. An output that refuses its first frame gets
//! ever later attempts, up to [`REFUSED_NS`] apart.

use super::{
    Options, Session, Start as _,
    devices::Devices,
    draw::Drawn,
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

#[cfg(feature = "unit-tests")]
mod tests;

/// Wakeup of [`Session::arm_retry`].
pub(super) const TOKEN: u64 = (1 << 55) + 7;

/// The kernel can drop the uevent of a connector that a probe already saw.
const RETRY_NS: u64 = 1_000_000_000;

/// Longest time between two attempts on an output that keeps refusing its first frame.
const REFUSED_NS: u64 = 30_000_000_000;

/// What a session still waits for.
#[derive(Default)]
pub(super) struct Wait {
    /// No output to show; the time of the next look for one.
    look_at: Option<u64>,
    /// Input devices could not be opened; the time of the next attempt.
    inputs_at: Option<u64>,
    /// What the timer is set to.
    armed: Option<u64>,
}

/// The first frame of an output that came back, until it reaches the screen.
#[derive(Default)]
pub(super) struct Returning {
    /// No frame reached the screen since the resume.
    waits: bool,
    /// First frames refused since one reached the screen.
    refusals: u32,
}

impl Returning {
    pub(super) fn waits(&self) -> bool {
        self.waits
    }

    pub(super) fn presented(&mut self) {
        *self = Self::default();
    }

    /// The level of what goes wrong with a frame: once a display refused its first one, every
    /// further attempt would only repeat the warning.
    pub(super) fn warn_level(&self) -> stilra_log::Level {
        if self.refusals == 0 {
            stilra_log::Level::Warn
        } else {
            stilra_log::Level::Debug
        }
    }

    /// The output refused its first frame. Returns the time until the next attempt; they
    /// come ever later.
    fn refused(&mut self) -> u64 {
        let delay = RETRY_NS << self.refusals.min(5);
        self.refusals = self.refusals.saturating_add(1);

        delay.min(REFUSED_NS)
    }

    fn found(&mut self) {
        self.waits = true;
    }
}

impl Wait {
    pub(super) fn active(&self) -> bool {
        self.look_at.is_some()
    }

    pub(super) fn look_now(&mut self) {
        if let Some(at) = &mut self.look_at {
            *at = 0;
        }
    }

    fn due(&self, now: impl FnOnce() -> u64) -> bool {
        self.look_at.is_some_and(|at| at <= now())
    }

    fn put_off(&mut self, now: u64, delay: u64) {
        self.look_at = Some(now.saturating_add(delay));
    }

    pub(super) fn put_off_inputs(&mut self, now: u64) {
        self.inputs_at = Some(now.saturating_add(RETRY_NS));
    }

    /// Whether to open input devices again; an attempt that fails puts off the next one.
    fn take_inputs(&mut self, now: impl FnOnce() -> u64) -> bool {
        let due = self.inputs_at.is_some_and(|at| at <= now());

        if due {
            self.inputs_at = None;
        }

        due
    }

    /// The time to set the timer to when it changed, 0 to stop it. Without it a still screen
    /// sleeps through the next look.
    fn rearm(&mut self) -> Option<u64> {
        let next = self.look_at.into_iter().chain(self.inputs_at).min();

        if next == self.armed {
            return None;
        }

        self.armed = next;
        // 0 stops the timer: a look that is due now gets the earliest time instead.
        Some(next.map_or(0, |at| at.max(1)))
    }

    fn found(&mut self) {
        self.look_at = None;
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
    devices.borrow_mut().last = Some(active.head.plan.clone());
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

/// Opens the session that draws on the returned display, or a dark one that waits for it.
pub(super) fn resume<'a>(
    (devices, poll, watchdog): (&'a RefCell<Devices>, &'a Poll, &'a StallWatchdog),
    options: &mut Options,
    state: &mut State,
    fd: OwnedFd,
) -> Result<Session<'a>> {
    use wm_profile_report::frames::gauges;

    gauges::request(gauges::RESUME);
    let last = devices.borrow_mut().last.take();
    let output = on_any_mode(options, |options| {
        let connector = last.as_ref().map(|plan| plan.connector);
        devices.borrow().resume(options, fd.try_clone()?, connector)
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

    let mut plan = last.ok_or(error).inspect(|plan| {
        stilra_log::warn!("kms", output = plan.name, "no display to resume; waiting");
    })?;
    plan.card = Card::from_file(fd.into())?;
    plan.card.atomic()?;
    let mut session = Session::new(plan, devices, poll, watchdog)?;
    session.wait_for_output(state)?;
    // Without a first frame nothing else opens the keyboards.
    session.reconcile_inputs(state)?;
    Ok(session)
}

/// The rest of the state follows the output that `session` drives from now on.
fn show(session: &mut Session<'_>, options: &Options, state: &mut State, planes: PreparedPlanes) {
    let plan = &session.head.plan;
    let size = (plan.mode.hdisplay.into(), plan.mode.vdisplay.into());

    planes.install(state);
    state.display_replaced(size, plan.refresh_mhz());

    if plan.color.hdr.is_none() && state.render.output_color.take().is_some() {
        state.set_output_color(Default::default());
    }

    options.start_color(state, Some(plan), "kms");
    session.wait.found();
    session.head.returning.found();
    state.display_returned();
    state.dirty.add(state.bounds());
    state
        .trace
        .push(Event::Number("kms-resume", state.clock.seq));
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

    if session.wait.take_inputs(stilra_sys::time::monotonic_ns) {
        session.reconcile_inputs(state)?;
    }

    session.follow_monitors(devices, options, state)?;

    if !session.wait.due(stilra_sys::time::monotonic_ns) {
        return Ok(session.arm_retry()?);
    }

    match session.replacement(devices, options, state) {
        Ok((prepared, planes)) => {
            if session.head.returning.refusals == 0 {
                stilra_log::info!("kms", output = prepared.plan.name, "display found");
            }
            session.head.install(prepared, state);
            show(session, options, state, planes);
        }
        Err(error) => {
            stilra_log::debug!("kms", "still no display: {error}");
            session.wait_for_output(state)?;
            session.probe();
        }
    }

    Ok(session.arm_retry()?)
}

impl Session<'_> {
    pub(super) fn waits_for_output(&self) -> bool {
        self.wait.active()
    }

    /// Draws the next frame. A dark session has nothing to draw on.
    pub(crate) fn draw(
        &mut self,
        state: &mut State,
        input: Option<&mut wayland_server::Display<State>>,
    ) -> Result<()> {
        state.discard_blanked_damage();

        if self.wait.active() {
            state.release_without_frame();
            return Ok(());
        }

        let drawn = if self.others.is_empty() {
            let output = self.head.output;
            state.draw_view(output, |state| self.head.draw_frame(state, input))??
        } else {
            self.draw_monitors(state, input)?
        };

        match drawn {
            Drawn::Refused => self.wait_after_refusal(state)?,
            Drawn::Lit => self.reconcile_inputs(state)?,
            Drawn::Settled => {}
        }

        Ok(())
    }

    /// Goes dark until [`step`] finds an output.
    pub(super) fn wait_for_output(&mut self, state: &mut State) -> Result<()> {
        self.wait
            .put_off(stilra_sys::time::monotonic_ns(), RETRY_NS);
        self.go_dark(state)
    }

    /// Goes dark after the returned output refused its first frame.
    fn wait_after_refusal(&mut self, state: &mut State) -> Result<()> {
        let delay = self.head.returning.refused();
        self.wait.put_off(stilra_sys::time::monotonic_ns(), delay);
        self.go_dark(state)
    }

    fn go_dark(&mut self, state: &mut State) -> Result<()> {
        self.head.cancel_repaint()?;
        self.arm_retry()?;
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
            let card = self.head.plan.card.as_fd().try_clone_to_owned()?;
            devices
                .borrow()
                .resume(options, card, Some(self.head.plan.connector))
        })?;
        plan.card = self.head.plan.card.clone();
        let planes = PreparedPlanes::new(options, state.render.gpu.is_some(), &plan)?;
        Ok((Prepared::new(plan)?, planes))
    }
}
