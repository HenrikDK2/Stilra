//! Leaving the display to another session and taking it back.
//!
//! The monitor can be unplugged or replaced while another console shows. The session then
//! has nothing to draw on, but it must not end: that would end every open program. It opens
//! its keyboards, so that a console switch still works, stays dark, and looks for an output
//! on every DRM uevent and every [`wait::RETRY_NS`]. An output that refuses its first frame gets
//! ever later attempts, up to [`wait::REFUSED_NS`] apart, and so does a display that no session
//! can be opened on at all.

use super::Options;
use super::Session;
use super::Start as _;
use super::devices::Devices;
use super::draw::Drawn;
use super::plan::ModeUnavailable;
use super::plan::Result;
use super::prepared::Prepared;
use super::start::PreparedPlanes;
use crate::commit::dmabuf::release::DmabufReleaseStateOps as _;
use crate::handlers::surface::color_management::ColorState as _;
use crate::output::output_size::display_replaced;
use crate::render::color_control::keeping_colors;
use crate::render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use crate::render::views::ViewsState as _;
use crate::session::idle::blank::IdleBlankState as _;
use crate::state::State;
use crate::state::access::AccessState as _;
use crate::trace::Event;
use std::cell::RefCell;
use std::io;
use std::os::fd::AsFd;
use std::os::fd::OwnedFd;
use stilra_sys::event::Poll;
use stilra_sys::event::StallWatchdog;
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
    // Another session shows something from now on.
    state.displays.unlit = false;
    let plan = active.head.plan.clone();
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
        let devices = devices.borrow();
        let last = devices.last.as_ref().map(|last| last.plan.connector);
        devices.resume(options, card.try_clone()?, last)
    });
    let found = output.and_then(|plan| {
        let planes = PreparedPlanes::new(options, state.render.gpu.is_some(), &plan)?;
        Ok((Session::new(plan, devices, poll, watchdog)?, planes))
    });

    let error = match found {
        Ok((mut session, planes)) => {
            options.note_monitor(&session.head.plan.name, &session.head.plan.description);
            show(&mut session, options, state, planes);
            // Nobody listened to plugging meanwhile.
            session.probe();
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
    // Nobody listened to plugging meanwhile.
    session.probe();
    // Without a first frame nothing else opens the keyboards.
    session.reconcile_inputs(state)?;
    stilra_log::warn!("kms", output = name, "no display to resume; waiting");
    Ok(session)
}

/// The rest of the state follows the output that `session` drives from now on.
fn show(session: &mut Session<'_>, options: &Options, state: &mut State, planes: PreparedPlanes) {
    let plan = &session.head.plan;
    let size = (plan.mode.hdisplay.into(), plan.mode.vdisplay.into());

    planes.install(state);
    display_replaced(state, session.head.output, size, plan.refresh_mhz());

    if plan.color.hdr.is_none() && crate::render::output_color::stop(state).is_some() {
        state.set_output_color(Default::default());
    }

    options.start_color(state, Some(plan), "kms");
    session.wait.found();
    session.monitors.last_gone = None;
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

    session.follow_monitors(devices, options, state)?;

    if !session.wait.due(stilra_sys::time::monotonic_ns) {
        return Ok(session.arm_retry()?);
    }

    match session.replacement(devices, options, state) {
        Ok((prepared, planes)) => {
            if session.wait.refusals == 0 {
                stilra_log::info!("kms", output = prepared.plan.name, "display found");
            }
            let output = devices.borrow_mut().numbers(&[&prepared.plan])[0];
            session.head.install(prepared, state);
            let same = std::mem::replace(&mut session.head.output, output) == output;
            // A monitor can be off for a moment, or turned off by its button.
            keeping_colors(state, same, |state| show(session, options, state, planes));
            // Others can be there as well.
            session.monitors.look_now();
        }
        Err(error) => {
            stilra_log::debug!("kms", "still no display: {error}");
            // Plugging in is announced, and the connectors are probed then.
            session.wait_for_output(state)?;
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

        self.head.warn_level = self.wait.warn_level();
        let fault = self.wait.returning() && self.monitors.check_fault("first").is_err();
        let drawn = if state.views.several() {
            self.draw_monitors(state, fault.then_some(self.head.output), input)
        } else if fault {
            Err("asked for by the test".into())
        } else {
            let output = self.head.output;
            let drawn = state.draw_view(output, |state| self.head.draw_frame(state, input));
            drawn.map_err(Into::into).and_then(|drawn| drawn)
        };

        if self.settle_frame(drawn, state)? == Drawn::Lit {
            self.reconcile_inputs(state)?;
        }

        Ok(())
    }

    /// Goes dark until [`step`] finds an output.
    pub(super) fn wait_for_output(&mut self, state: &mut State) -> Result<()> {
        self.wait.put_off(stilra_sys::time::monotonic_ns());
        self.go_dark(state)
    }

    /// Whatever keeps the first frame off the returned display is tried again later; any
    /// other failed frame ends the session.
    fn settle_frame(&mut self, drawn: Result<Drawn>, state: &mut State) -> Result<Drawn> {
        let level = self.wait.warn_level();
        let mut settled = Drawn::Settled;
        let drawn = drawn.map(|drawn| settled = drawn);
        let forgiven = self.wait.forgive(drawn, stilra_sys::time::monotonic_ns)?;

        if let Some(error) = forgiven {
            stilra_log::event!(
                level,
                "kms",
                "the returned display refused its first frame: {error}"
            );
            self.go_dark(state)?;
        }

        Ok(settled)
    }

    fn go_dark(&mut self, state: &mut State) -> Result<()> {
        // What asked for a look before would cut the wait short.
        self.monitors.forget_look();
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
            let connector = Some(self.head.plan.connector);
            devices.borrow().resume(options, card, connector)
        })?;
        plan.card = self.head.plan.card.clone();
        let planes = PreparedPlanes::new(options, state.render.gpu.is_some(), &plan)?;
        Ok((Prepared::new(plan)?, planes))
    }
}
