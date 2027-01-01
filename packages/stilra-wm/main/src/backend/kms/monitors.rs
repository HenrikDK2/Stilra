//! The monitors beside the one a session starts with, and how they come and go.
//!
//! The kernel only announces that something changed on a connector. After a burst of such
//! news the connectors are probed on a thread, then [`Session::look`] compares what is
//! connected with what is lit. A running monitor keeps its hardware; a new one gets what is
//! left, or stays dark with a notice that says why.
use super::devices::Devices;
use super::draw::Drawn;
use super::plan::Result;
use super::{Head, Options, Session};
use crate::render::gpu::propagation::PropagationStateOps as _;
use crate::render::views::ViewsState as _;
use crate::state::State;
use std::cell::RefCell;
use std::io;
use std::os::fd::AsFd;
use stilra_sys::event::{Poll, Timer};
use stilra_sys::time::monotonic_ns;
use wm_core::config::NamedOutput;
use wm_kms::heads::probe::Probe;
use wm_kms::heads::settle::Settle;

mod find;
mod lid;
mod light;
mod link;
mod look;
use wm_kms_heads::rest;
mod settings;
use wm_kms_scanout::stop;

pub(super) use wm_kms_heads::rest::Pauses;

/// Wakeup of the probe that ended.
const PROBE: u64 = (1 << 55) + 8;

/// Wakeup of the time to look at the connectors.
const LOOK: u64 = (1 << 55) + 9;

/// Wakeup of a repaint timer: this plus the id of its output.
const REPAINT: u64 = (1 << 55) + 64;

/// When to look for monitors.
pub(super) struct Monitors<'a> {
    settle: Settle,
    /// Without it the kernel's own knowledge has to do.
    probe: Option<Probe>,
    timer: Timer,
    /// What the timer is set to.
    armed: Option<u64>,
    /// A monitor that dropped its line has until then to return, and one that failed gets
    /// another try.
    returns: Option<u64>,
    /// When a monitor last came on or was asked to.
    woke: Option<u64>,
    /// How often looking for new monitors failed lately.
    tries: rest::Pauses,
    /// Monitors that failed with their first pictures.
    rests: rest::Rests,
    /// Outputs of the desktop whose monitor was not lit in the last pass.
    unlit: Vec<u32>,
    /// The output of the last monitor, which is gone. The desktop hears when it is off.
    pub(super) last_gone: Option<u32>,
    /// CRTCs to turn off.
    stops: stop::Stops,
    /// Monitors turned off, whose framebuffers the driver may still read until then.
    gone: Vec<(u64, light::Gone<'a>)>,
    look: bool,
    /// More monitors wait until the last one runs.
    coming: bool,
    /// Something from before this session may still run, once the monitors are lit.
    strays: bool,
    lid: lid::Lid<'a>,
    /// Monitors that cannot light up and why, as the user was told.
    dark: Vec<(String, String)>,
    /// `WM_TEST_KMS_FAULTS`: steps with a new monitor that fail, each as
    /// often as it is named: `find,add,frame,frame`. `first` is the first picture of a
    /// display that came back.
    faults: String,
    /// The settings the lit monitors follow, from the first pass on.
    applied: Option<Vec<NamedOutput>>,
}

impl Monitors<'_> {
    /// Looks once at the start, for the monitors beside the first.
    pub(super) fn new(poll: &Poll) -> io::Result<Self> {
        let probe = Probe::new()
            .and_then(|probe| poll.watch(probe.as_fd(), PROBE).map(|()| probe))
            .inspect_err(|error| stilra_log::warn!("kms", "monitor probe: {error}"));

        Ok(Self {
            settle: Settle::default(),
            probe: probe.ok(),
            timer: Timer::registered(poll, LOOK)?,
            armed: None,
            returns: None,
            woke: None,
            tries: Default::default(),
            rests: Default::default(),
            unlit: Vec::new(),
            last_gone: None,
            stops: Default::default(),
            gone: Vec::new(),
            look: true,
            coming: false,
            strays: false,
            lid: Default::default(),
            dark: Vec::new(),
            faults: stilra_sys::test_string!("WM_TEST_KMS_FAULTS").unwrap_or_default(),
            applied: None,
        })
    }

    /// The kernel announced a change.
    pub(super) fn changed(&mut self) {
        self.settle.event(monotonic_ns());
    }

    pub(super) fn look_now(&mut self) {
        self.look = true;
    }

    /// The session goes dark and looks by its own clock. What is plugged in from now on, or
    /// was announced and waits for its probe, still brings a look.
    pub(super) fn forget_look(&mut self) {
        self.look = false;
        self.coming = false;
    }

    /// Whether `token` was a wakeup of this; the loop then runs [`Session::follow_monitors`].
    pub(super) fn woke(&mut self, token: u64) -> io::Result<bool> {
        match token {
            PROBE => {
                if let Some(probe) = &mut self.probe
                    && probe.finished()?
                {
                    self.look = true;

                    // The next pass probes once more.
                    if probe.stale() {
                        self.settle.event(0);
                    }
                }
            }
            LOOK => {
                self.timer.expired()?;
                self.armed = None;
            }
            lid::TOKEN => self.look |= self.lid.moved(),
            _ => return Ok(false),
        }

        Ok(true)
    }

    /// Whether to look at the connectors now.
    fn take_look(&mut self, now: u64) -> bool {
        self.look |= self.returns.take_if(|returns| *returns <= now).is_some();

        for (until, gone) in &mut self.gone {
            // Freeing what a CRTC still shows would wait for the driver.
            if self.stops.waits_for(gone.crtc()) {
                *until = now.saturating_add(light::LETTING_GO_NS);
            }
        }

        self.gone.retain(|(until, _)| *until > now);

        std::mem::take(&mut self.look)
    }

    pub(super) fn check_fault(&mut self, step: &str) -> io::Result<()> {
        if !self.faults.contains(step) {
            return Ok(());
        }

        self.faults = self.faults.replacen(step, "", 1);
        Err(io::Error::other("asked for by the test"))
    }

    /// Looking for new monitors failed: the next try, ever later.
    fn try_later(&mut self, now: u64) {
        self.tries.failed(now);

        if let Some(at) = self.tries.until(now) {
            self.look_at(at);
        }
    }

    /// A look is due at `at` at the latest.
    fn look_at(&mut self, at: u64) {
        self.returns = Some(self.returns.map_or(at, |returns| returns.min(at)));
    }

    /// Wakes the loop for whatever comes next.
    pub(super) fn arm(&mut self) -> io::Result<()> {
        let next = (self.settle.due().into_iter())
            .chain(self.returns)
            .chain(self.gone.iter().map(|(until, _)| *until))
            .chain(self.stops.next())
            .chain(self.look.then_some(1))
            .min();

        if next != self.armed {
            self.timer.set_at(next.map_or(0, |at| at.max(1)))?;
            self.armed = next;
        }

        Ok(())
    }
}

impl<'a> Session<'a> {
    pub(super) fn heads(&self) -> impl Iterator<Item = &Head<'a>> {
        std::iter::once(&self.head).chain(&self.others)
    }

    pub(super) fn heads_mut(&mut self) -> impl Iterator<Item = &mut Head<'a>> {
        std::iter::once(&mut self.head).chain(&mut self.others)
    }

    /// The monitor of `output`, if it is lit.
    pub(super) fn head_of(&self, output: u32) -> Option<&Head<'a>> {
        self.heads().find(|head| head.output == output)
    }

    pub(super) fn head_of_mut(&mut self, output: u32) -> Option<&mut Head<'a>> {
        self.heads_mut().find(|head| head.output == output)
    }

    /// Follows plugging and unplugging. Runs every pass of the loop.
    pub(super) fn follow_monitors(
        &mut self,
        devices: &RefCell<Devices>,
        options: &mut Options,
        state: &mut State,
    ) -> Result<()> {
        let now = monotonic_ns();

        if self.monitors.settle.take(now) {
            self.probe();
        }

        if !self.waits_for_output() {
            self.follow_settings(devices, options, state);
        }

        // One can have been unplugged while the screens were off.
        let woke = self.heads().filter_map(|head| head.lit_since).max();

        if std::mem::replace(&mut self.monitors.woke, woke) != woke {
            self.monitors.look |= !self.others.is_empty();
        }

        self.monitors.look |= self.monitors.coming && self.settled();

        if self.monitors.take_look(now) {
            self.wait.look_now();

            // The monitors that run go on whatever happened to another one.
            if !self.waits_for_output()
                && let Err(error) = self.look(devices, options, state)
            {
                stilra_log::warn!("kms", "looking for monitors: {error}");
            }
        }

        self.stop_crtcs(state);

        Ok(self.monitors.arm()?)
    }

    /// Asks the monitors what they are; the look follows when they answered.
    pub(super) fn probe(&mut self) {
        let started = match &mut self.monitors.probe {
            Some(probe) => probe.start(&self.head.plan.card),
            None => Err(io::ErrorKind::Unsupported.into()),
        };

        if let Err(error) = started {
            stilra_log::debug!("kms", "monitors not probed: {error}");
            // A dark session looks by its own clock.
            self.monitors.look |= !self.waits_for_output();
        }
    }

    /// Draws every monitor that has something new and is ready for it. None waits for the
    /// refresh of another; one that fails goes dark alone. A test can have `refused` fail.
    pub(super) fn draw_monitors(
        &mut self,
        state: &mut State,
        mut refused: Option<u32>,
        mut input: Option<&mut wayland_server::Display<State>>,
    ) -> Result<Drawn> {
        let mut outcome = Drawn::Settled;
        let mut fault = self.others.last().map(|head| head.output);
        fault.take_if(|_| self.monitors.check_fault("frame").is_ok());
        // Commits taken with one monitor's frame can be for another one, once per monitor.
        let rounds = self.others.len() + 1;

        for _ in 0..rounds {
            state.deal_damage(State::spread_damage);
            let mut failed = Vec::new();

            for head in self.heads_mut() {
                if refused.take_if(|output| *output == head.output).is_some() {
                    failed.push((head.output, "asked for by the test".to_owned()));
                    continue;
                }

                let drawn = state.draw_view(head.output, |state| {
                    head.draw_frame(state, input.as_deref_mut())
                });

                match drawn.map_err(Into::into).and_then(|drawn| drawn) {
                    Ok(_) if fault.take_if(|output| *output == head.output).is_some() => {
                        failed.push((head.output, "asked for by the test".to_owned()));
                    }
                    Ok(Drawn::Settled) => {}
                    Ok(Drawn::Lit) => outcome = Drawn::Lit,
                    Err(error) => failed.push((head.output, error.to_string())),
                }
            }

            for (output, reason) in failed {
                self.give_up(output, &reason, state)?;
            }

            if self.waits_for_output() {
                break;
            }

            if state.dirty.is_empty() {
                break;
            }
        }

        Ok(outcome)
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
