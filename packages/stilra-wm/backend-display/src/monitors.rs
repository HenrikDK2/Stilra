//! The monitors beside the one a session starts with, and how they come and go.
//!
//! The kernel only announces that something changed on a connector. After a burst of such
//! news the connectors are probed on a thread, then [`Display::look`] compares what is
//! connected with what is lit. A running monitor keeps its hardware; a new one gets what is
//! left, or stays dark with a notice that says why.
use crate::Display;
use std::cell::RefCell;
use std::io;
use stilra_sys::time::monotonic_ns;
use wm_backend_kms::devices::Devices;
use wm_backend_kms::draw::Drawn;
use wm_backend_kms::head::Head;
use wm_compose::propagation::PropagationStateOps as _;
use wm_dispatch_base::output_cycle::OutputEffects;
use wm_kms_plan::plan::Options;
use wm_kms_plan::plan::Result;
use wm_render::views::ViewsState as _;
use wm_state::State;

mod find;
mod lid;
mod light;
mod link;
mod look;
mod settings;

/// Wakeup of a repaint timer: this plus the id of its output.
const REPAINT: u64 = (1 << 55) + 64;

impl<'a> Display<'a> {
    pub fn heads(&self) -> impl Iterator<Item = &Head<'a>> {
        std::iter::once(&self.head).chain(&self.others)
    }

    pub fn heads_mut(&mut self) -> impl Iterator<Item = &mut Head<'a>> {
        std::iter::once(&mut self.head).chain(&mut self.others)
    }

    /// The monitor of `output`, if it is lit.
    pub fn head_of(&self, output: u32) -> Option<&Head<'a>> {
        self.heads().find(|head| head.output == output)
    }

    pub fn head_of_mut(&mut self, output: u32) -> Option<&mut Head<'a>> {
        self.heads_mut().find(|head| head.output == output)
    }

    /// Follows plugging and unplugging. Runs every pass of the loop.
    pub fn follow_monitors<E: OutputEffects>(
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
            self.follow_settings::<E>(devices, options, state);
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
                && let Err(error) = self.look::<E>(devices, options, state)
            {
                stilra_log::warn!("kms", "looking for monitors: {error}");
            }
        }

        self.stop_crtcs(state);

        Ok(self.monitors.arm()?)
    }

    /// Asks the monitors what they are; the look follows when they answered.
    pub fn probe(&mut self) {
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
    pub fn draw_monitors<E: OutputEffects>(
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
                self.give_up::<E>(output, &reason, state)?;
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

#[cfg(test)]
mod tests;
