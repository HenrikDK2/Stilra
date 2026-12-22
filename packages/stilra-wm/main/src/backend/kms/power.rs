//! Display power: a blanked output that presented its black frame commits its CRTC
//! `ACTIVE = 0`; the first draw after a wake modesets it back with the current mode,
//! VRR, color signalling and a full frame. The fake clock follows the same steps.
//!
//! The KMS backend drives one connector and never re-plans it on hotplug, so a monitor
//! that drops its link in standby keeps its output, workspaces and configuration. A wake
//! that finds the connector disconnected stays dark and retries on the next DRM uevent
//! or after [`RETRY_NS`].

use super::{Phase, Plan, Session, draw::reuse::Device, plan::Result};
use crate::{state::State, trace::Event};
use std::{io, os::fd::AsFd};
use stilra_sys::event::Poll;
use stilra_sys_display::{device::DrmMonitor, drm};

#[cfg(feature = "unit-tests")]
#[path = "power_tests.rs"]
mod tests;

/// DRM uevents while a wake waits for its connector.
pub(super) const TOKEN: u64 = (1 << 55) + 5;

/// A refused wake retries at most this often without a uevent.
const RETRY_NS: u64 = 1_000_000_000;

/// What the next draw does about display power.
#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    /// Draw as usual: the CRTC runs and is either needed or still presenting black.
    Run,
    /// The CRTC is off and stays off: no compose, flip or vblank request.
    Hold,
    /// Commit `ACTIVE = 0` now.
    Off,
    /// Modeset the CRTC back on with a full frame.
    Wake,
}

#[derive(Default)]
pub(crate) struct Power {
    off: bool,
    /// The driver refused `ACTIVE = 0`: the black frame stays until the next unblank.
    refused: bool,
    /// The modeset of the current draw turns the CRTC back on.
    waking: bool,
    /// A wake found the connector gone: retry not before this time or a uevent.
    retry_at: Option<u64>,
}

impl Power {
    /// `dark`: the output presented black and nothing needs it composed. `settled`: no
    /// flip, vblank or modeset is in flight.
    pub(crate) fn step(&mut self, dark: bool, settled: bool, now: u64) -> Step {
        if !dark {
            self.refused = false;
        }

        match (self.off, dark) {
            (true, true) => {
                self.waking = false;
                self.retry_at = None;
                Step::Hold
            }
            (true, false) if self.retry_at.is_some_and(|at| now < at) => Step::Hold,
            (true, false) => {
                self.waking = true;
                Step::Wake
            }
            (false, true) if settled && !self.refused => Step::Off,
            (false, _) => Step::Run,
        }
    }

    pub(crate) fn powered_off(&mut self, ok: bool) {
        self.off = ok;
        self.refused = !ok;
    }

    /// The wake modeset landed.
    pub(crate) fn woke(&mut self) -> bool {
        let woke = std::mem::take(&mut self.waking);
        if woke {
            self.off = false;
            self.retry_at = None;
        }
        woke
    }

    fn wake_refused(&mut self, now: u64) {
        self.waking = false;
        self.retry_at = Some(now.saturating_add(RETRY_NS));
    }

    pub(super) fn retry_at(&self) -> Option<u64> {
        self.retry_at
    }

    #[cfg(feature = "unit-tests")]
    pub(crate) fn off(&self) -> bool {
        self.off
    }
}

/// Commits the CRTC's `ACTIVE` alone; the mode, planes and signalling stay programmed.
pub(super) fn set_active<D: Device>(
    device: &D,
    crtc: u32,
    property: u32,
    on: bool,
) -> io::Result<()> {
    let mut request = device.request();
    device.set(&mut request, crtc, property, on.into())?;
    device.commit(&request, drm::ALLOW_MODESET, 0)
}

/// Resets `link-status` to `Good` (0) in `request` when the connector exposes it.
pub(super) fn retrain_with<D: Device>(
    device: &D,
    connector: u32,
    request: &mut D::Request,
) -> io::Result<()> {
    if let Some(link) = device
        .properties(connector, drm::CONNECTOR)?
        .get(drm::LINK_STATUS)
    {
        device.set(request, connector, link.id, 0)?;
    }
    Ok(())
}

/// A wake modeset also retrains a link the sink dropped in standby.
pub(super) fn retrain(power: &Power, plan: &Plan, request: &mut drm::AtomicRequest) -> Result<()> {
    if power.waking
        && let Err(error) = retrain_with(&plan.card, plan.connector, request)
    {
        stilra_log::warn!("kms", "display wake link-status skipped ({error})");
    }
    Ok(())
}

/// Records a refused wake and returns `true` when `power` was waking.
pub(super) fn record_wake_refusal(
    power: &mut Power,
    state: &mut State,
    now: u64,
    gone: bool,
    error: &io::Error,
) -> bool {
    if !power.waking {
        return false;
    }
    power.wake_refused(now);
    state.trace.push(Event::Number("kms-power-refused", 1));
    let why = if gone {
        "waits for its connector"
    } else {
        "refused; retrying"
    };
    stilra_log::warn!("kms", "display wake {why} ({error})");
    true
}

/// Wake modeset failed: keep the output dark and retry on DRM uevents or [`RETRY_NS`],
/// whether the connector dropped or the driver transiently refused wake.
pub(super) fn wake_refused(
    (power, uevents): (&mut Power, &mut Option<DrmMonitor>),
    poll: &Poll,
    plan: &Plan,
    state: &mut State,
    error: &io::Error,
) -> bool {
    if !power.waking {
        return false;
    }
    let gone = plan
        .card
        .connector(plan.connector)
        .is_ok_and(|connector| connector.connection != 1);
    record_wake_refusal(power, state, stilra_sys::time::monotonic_ns(), gone, error);
    watch_connectors(uevents, poll);
    true
}

/// Without the watch the caller's retry timer still finds the connector.
pub(super) fn watch_connectors(uevents: &mut Option<DrmMonitor>, poll: &Poll) {
    if uevents.is_some() {
        return;
    }

    match DrmMonitor::subscribe()
        .and_then(|monitor| poll.watch(monitor.as_fd(), TOKEN).map(|()| monitor))
    {
        Ok(monitor) => *uevents = Some(monitor),
        Err(error) => stilra_log::warn!("kms", "connector watch: {error}"),
    }
}

impl Session<'_> {
    /// Applies the power step before a draw; returns whether the draw stops here.
    pub(super) fn power_gate(&mut self, state: &mut State) -> Result<bool> {
        if self.phase != Phase::Active {
            return Ok(false);
        }
        let dark = state.output_may_sleep(state.outputs[0].id);
        let settled = self.pending.is_none()
            && !self.retry_flip.pending()
            && !self.vblank.pending()
            && !self.modeset;
        match self
            .power
            .step(dark, settled, stilra_sys::time::monotonic_ns())
        {
            Step::Run => Ok(false),
            Step::Hold => Ok(true),
            Step::Off => {
                self.power_off(state)?;
                Ok(true)
            }
            Step::Wake => {
                self.modeset = true;
                self.cursor_moved = true;
                state.dirty.add(state.bounds());
                for buffer in &mut self.buffers {
                    buffer.damage.add(state.bounds());
                }
                Ok(false)
            }
        }
    }

    fn power_off(&mut self, state: &mut State) -> io::Result<()> {
        let result = self.active_property().and_then(|property| {
            self.watchdog.restart();
            let result = set_active(&self.plan.card, self.plan.crtc, property, false);
            self.watchdog.restart();
            result
        });
        self.power.powered_off(result.is_ok());

        if let Err(error) = result {
            stilra_log::warn!("kms", "display power-off refused ({error}); showing black");
            return Ok(());
        }
        self.vblank.cancel(state);
        self.cancel_repaint()?;
        state.trace.push(Event::Number("kms-power", 0));
        stilra_log::info!("kms", "display powered off");
        Ok(())
    }

    fn active_property(&self) -> io::Result<u32> {
        self.plan
            .props
            .iter()
            .find(|(object, key, ..)| *object == self.plan.crtc && key == "ACTIVE")
            .map(|(_, _, id, _)| *id)
            .ok_or_else(|| io::Error::other("no CRTC ACTIVE property"))
    }

    /// The wake modeset landed: the output shows its first frame.
    pub(super) fn power_woke(&mut self, state: &mut State) {
        if !self.power.woke() {
            return;
        }
        self.unwatch_connectors();
        state.trace.push(Event::Number("kms-power", 1));
        stilra_log::info!("kms", "display powered on");
    }

    pub(super) fn unwatch_connectors(&mut self) {
        if let Some(monitor) = self.uevents.take() {
            let _ = self.poll.unwatch(monitor.as_fd());
        }
    }

    /// A DRM uevent while a wake or a resume waits: try again in this pass.
    pub(super) fn power_uevent(&mut self) -> io::Result<()> {
        let changed = match &self.uevents {
            Some(monitor) => match monitor.changed() {
                Ok(changed) => changed,
                Err(error) => {
                    stilra_log::warn!("kms", "connector watch read: {error}");
                    self.unwatch_connectors();
                    false
                }
            },
            None => false,
        };
        if changed {
            wm_profile_report::frames::gauges::request(
                wm_profile_report::frames::gauges::OUTPUT_HOTPLUG,
            );
            self.power.retry_at = None;
            self.wait.look_now();
            self.cancel_repaint()?;
        }
        Ok(())
    }

    /// Arms the repaint timer for `RETRY_NS` after a refused DPMS wake so recovery
    /// does not rely solely on DRM uevents.
    pub(super) fn arm_wake_retry(&mut self) -> io::Result<()> {
        if let Some(at) = self.power.retry_at() {
            self.timer.set_at(at)?;
            self.deadline = Some(at);
        }
        Ok(())
    }
}
