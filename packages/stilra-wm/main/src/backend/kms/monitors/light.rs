//! Turning monitors on beside running ones, and off again.
use super::REPAINT;
use crate::{
    backend::kms::{
        Head, Options, Phase, Plan, Session, Start as _,
        devices::Devices,
        head::Company,
        plan::Result,
        prepared::{Prepared, initial_request},
        start::PreparedPlanes,
    },
    state::State,
};
use std::{cell::RefCell, io};
use stilra_sys::time::monotonic_ns;
use stilra_sys_display::drm;
use wm_kms::heads::{ladder, off};
use wm_kms::plan::Wanted;

/// The driver has let go of the last picture of a monitor by then.
const LETTING_GO_NS: u64 = 1_000_000_000;

/// A monitor whose configuration the driver accepted.
pub(super) struct Ready {
    prepared: Prepared,
    planes: PreparedPlanes,
}

impl Ready {
    pub(super) fn plan(&self) -> &Plan {
        &self.prepared.plan
    }
}

/// What the driver may still read of a monitor that was turned off.
pub(super) struct Gone<'a> {
    /// Owns the framebuffers in memory of the CPU.
    head: Head<'a>,
    /// Those of client buffers and of the renderer.
    framebuffers: Vec<u32>,
}

impl Drop for Gone<'_> {
    fn drop(&mut self) {
        for fb in self.framebuffers.drain(..) {
            let _ = self.head.plan.card.remove_fb(fb);
        }
    }
}

impl<'a> Session<'a> {
    /// Prepares `plan`, at the best mode the driver accepts beside the running monitors.
    pub(super) fn ready(
        &self,
        plan: Plan,
        devices: &RefCell<Devices>,
        options: &Options,
        state: &mut State,
    ) -> Result<Ready> {
        let routes = self.routes(state);
        let taken: Vec<u32> = routes
            .iter()
            .flat_map(|route| route.overlays.clone())
            .collect();
        let (name, best) = (plan.name.clone(), plan.mode);
        let modes = plan.card.connector(plan.connector)?.modes;
        let wanted = |mode| Wanted {
            held: &routes,
            only: Some((plan.connector, mode)),
            ..Wanted::ONE
        };
        let mut accepted = None;
        let (rung, mode) = ladder::climb_down(&ladder::ladder(&modes, best), |mode| {
            let at_mode = if same_mode(mode, &best) {
                plan.clone()
            } else {
                devices
                    .borrow()
                    .find(options, &plan.card, &wanted(*mode))
                    .map_err(|error| io::Error::other(error.to_string()))?
                    .and_then(|mut found| found.lit.pop())
                    .ok_or(io::ErrorKind::NotFound)?
            };
            let prepared =
                Prepared::new(at_mode).map_err(|error| io::Error::other(error.to_string()))?;
            initial_request(&prepared.plan, &prepared.initial)
                .map_err(|error| io::Error::other(error.to_string()))?
                .commit(drm::TEST_ONLY | drm::ALLOW_MODESET, 0)?;
            accepted = Some(prepared);
            Ok(())
        })
        .map_err(|error| format!("the display hardware cannot drive it as well ({error})"))?;
        let prepared = accepted.ok_or("no mode was tried")?;

        if rung > 0 {
            stilra_log::warn!(
                "kms",
                output = name,
                size = (mode.hdisplay, mode.vdisplay),
                refresh_mhz = prepared.plan.refresh_mhz(),
                "the monitor runs a lower mode beside the others"
            );
        }

        let gpu = state.render.gpu.is_some();
        let planes = PreparedPlanes::beside(options, gpu, &prepared.plan, &taken)?;

        Ok(Ready { prepared, planes })
    }

    /// Lights a monitor as output `output`; its first frame turns it on.
    pub(super) fn add(
        &mut self,
        (monitor, output): (Ready, u32),
        options: &Options,
        state: &mut State,
    ) -> Result<()> {
        if !state.outputs.iter().any(|known| known.id == output) {
            // It is turned off in the config, or no workspace is left for it.
            return Ok(());
        }

        self.monitors.check_fault("add")?;
        let Ready { prepared, planes } = monitor;
        let mut head = Head::of(
            prepared,
            (output, REPAINT + u64::from(output)),
            self.poll,
            self.head.watchdog,
        )?;
        head.company = Company::Beside;
        self.head.company = Company::Beside;
        state.split_views(&[self.head.output, output]);
        state.in_view(output, |state| {
            planes.install(state);
            options.start_color(state, Some(&head.plan), "kms");
        });
        stilra_log::info!("kms", output = head.plan.name, id = output, "monitor added");
        self.others.push(head);

        Ok(())
    }

    /// The monitor of `output` cannot go on; the others do.
    pub(super) fn give_up(&mut self, output: u32, reason: &str, state: &mut State) -> Result<()> {
        if self.others.is_empty() {
            return Err(reason.to_owned().into());
        }

        let name = self.heads().find(|head| head.output == output);
        let name = name.map(|head| head.plan.name.clone()).unwrap_or_default();
        stilra_log::warn!("kms", output = name, "monitor turned off: {reason}");
        self.take_down(output, state);
        self.tell_desktop(&[], false, state);
        state.show_notice(&format!("{name}: {reason}"));

        Ok(())
    }

    /// Turns off the monitor of `output`, which is not the only one.
    pub(super) fn take_down(&mut self, output: u32, state: &mut State) {
        let head = if self.head.output == output {
            let next = self.others.remove(0);
            std::mem::replace(&mut self.head, next)
        } else {
            let Some(index) = self.others.iter().position(|head| head.output == output) else {
                return;
            };
            self.others.remove(index)
        };
        let gone = state.in_view(output, |state| turn_off(head, state));
        state.drop_view(output);
        self.monitors
            .gone
            .push((monotonic_ns().saturating_add(LETTING_GO_NS), gone));

        // The one that is left draws the whole desktop, and may block for a modeset.
        if self.others.is_empty() {
            self.head.company = Company::Alone;
        }
    }

    /// Turns off what the console or another session left running, which would hold hardware
    /// and a picture from before. Waits until every monitor shows its first frame.
    pub(super) fn stop_strays(&mut self) -> io::Result<()> {
        let shown = self.heads().all(|head| head.lit_since.is_some());

        if !self.monitors.strays || !shown {
            return Ok(());
        }

        self.monitors.strays = false;
        let card = &self.head.plan.card;
        let kept: Vec<u32> = self.heads().map(|head| head.plan.crtc).collect();
        let strays = off::strays(card, &kept)?;

        if !strays.is_empty() {
            stilra_log::info!("kms", crtcs = strays, "turning off what nobody uses");
            switch_off(card, &strays, "left from before");
        }

        Ok(())
    }

    /// The last monitor is gone. Programs go on; the next one that is plugged in shows them.
    pub(super) fn lose_last(&mut self, state: &mut State) -> Result<()> {
        let head = &mut self.head;
        stilra_log::info!("kms", output = head.plan.name, "no monitor is left");
        switch_off(&head.plan.card, &[head.plan.crtc], &head.plan.name);
        head.vblank.cancel(state);
        head.lit_since = None;

        if head.pending.take().is_some() {
            state.finish_dma_release();
        }

        self.wait_for_output(state)
    }
}

/// Whether a monitor shows the same with both.
pub(super) fn same_mode(one: &drm::Mode, other: &drm::Mode) -> bool {
    let timing = |mode: &drm::Mode| {
        let visible = (mode.hdisplay, mode.vdisplay);
        (visible, mode.clock, mode.htotal, mode.vtotal, mode.flags)
    };

    timing(one) == timing(other)
}

/// Without a wait: a dead link must not hold up the monitors that run.
fn switch_off(card: &drm::Card, crtcs: &[u32], name: &str) {
    let off = off::request(card, crtcs).and_then(|request| {
        request
            .commit(drm::NONBLOCK | drm::ALLOW_MODESET, 0)
            .or_else(|_| request.commit(drm::ALLOW_MODESET, 0))
    });

    if let Err(error) = off {
        stilra_log::warn!("kms", output = name, "turning the monitor off: {error}");
    }
}

fn turn_off<'a>(mut head: Head<'a>, state: &mut State) -> Gone<'a> {
    switch_off(&head.plan.card, &[head.plan.crtc], &head.plan.name);
    // The CRTC is off: there is no signalling left to restore.
    head.phase = Phase::Paused;
    head.vblank.cancel(state);

    if head.pending.take().is_some() {
        state.finish_dma_release();
    }

    let card = head.plan.card.clone();
    head.clips.reset(&card);
    state.direct.planes = None;
    let framebuffers = state
        .direct
        .scanout
        .take()
        .map(|scanout| scanout.into_framebuffers())
        .unwrap_or_default();

    Gone { head, framebuffers }
}
