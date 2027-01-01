//! Display power: a blanked output that presented its black frame commits its CRTC
//! `ACTIVE = 0`; the first draw after a wake modesets it back with the current mode,
//! VRR, color signalling and a full frame. The fake clock follows the same steps.
//!
//! The KMS backend drives one connector and never re-plans it on hotplug, so a monitor
//! that drops its link in standby keeps its output, workspaces and configuration. A wake
//! that finds the connector disconnected stays dark and retries on the next DRM uevent
//! or after [`RETRY_NS`].

use super::frame_trace::EBUSY;
use super::head::Company;
use super::plan::Result;
use super::{Head, Phase, Plan, Session};
use crate::render::views::frame::ViewsFrameState as _;
use crate::session::idle::blank::IdleBlankState as _;
use crate::state::State;
use crate::trace::Event;
use std::io;
use stilra_sys::time::monotonic_ns;
use stilra_sys_display::drm;
use wm_kms_scanout::reuse::Device;

#[cfg(feature = "unit-tests")]
mod tests;

/// A refused wake retries at most this often without a uevent.
const RETRY_NS: u64 = 1_000_000_000;

/// Until a driver that is busy with another monitor is asked again.
pub(super) const BUSY_NS: u64 = 20_000_000;

/// A connected monitor beside others that refuses to wake this often starts over like one
/// that was just plugged in, which can end in a lower mode.
const REFUSALS: u32 = 3;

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
    /// Wakes in a row that the driver refused although the monitor is connected.
    refusals: u32,
}

impl Power {
    /// Whether waiting any longer is of no use beside other monitors.
    pub(super) fn hopeless(&self) -> bool {
        self.refusals >= REFUSALS
    }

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

    /// The driver lost the link to the monitor and shows nothing until a modeset trains it
    /// again, as after standby.
    pub(super) fn lost_link(&mut self) {
        self.off = true;
        self.retry_at = None;
    }

    /// The wake modeset landed.
    pub(crate) fn woke(&mut self) -> bool {
        let woke = std::mem::take(&mut self.waking);
        if woke {
            self.off = false;
            self.retry_at = None;
            self.refusals = 0;
        }
        woke
    }

    fn wake_refused(&mut self, now: u64, gone: bool) {
        self.waking = false;
        self.refusals = if gone { 0 } else { self.refusals + 1 };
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

/// Clears the CRTC's `ACTIVE` alone; the mode, planes and signalling stay programmed.
/// `queue` is `NONBLOCK` beside other monitors.
pub(super) fn sleep<D: Device>(device: &D, crtc: u32, property: u32, queue: u32) -> io::Result<()> {
    let mut request = device.request();
    device.set(&mut request, crtc, property, 0)?;
    device.commit(&request, drm::ALLOW_MODESET | queue, 0)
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
    power.wake_refused(now, gone);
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
    power: &mut Power,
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
    record_wake_refusal(power, state, monotonic_ns(), gone, error);
    true
}

impl Head<'_> {
    /// Applies the power step before a draw; returns whether the draw stops here.
    pub(super) fn power_gate(&mut self, state: &mut State) -> Result<bool> {
        if self.phase != Phase::Active {
            return Ok(false);
        }
        let dark = state.output_may_sleep(state.drawn_output().id);
        let settled = self.pending.is_none()
            && !self.retry_flip.pending()
            && !self.vblank.pending()
            && !self.modeset;
        match self.power.step(dark, settled, monotonic_ns()) {
            Step::Run => Ok(false),
            Step::Hold => {
                if dark {
                    self.lit_since = None;
                }
                Ok(true)
            }
            Step::Off => {
                self.power_off(state)?;
                Ok(true)
            }
            Step::Wake => {
                self.modeset = true;
                self.pointer.moved = true;
                state.dirty.add(state.drawn_area());
                for buffer in &mut self.buffers {
                    buffer.damage.fill();
                }
                Ok(false)
            }
        }
    }

    fn power_off(&mut self, state: &mut State) -> io::Result<()> {
        let result = self.active_property().and_then(|property| {
            self.watchdog.restart();
            let queue = self.company.queue();
            let result = sleep(&self.plan.card, self.plan.crtc, property, queue);
            self.watchdog.restart();
            result
        });

        // Another monitor changes at the moment; the next pass asks again.
        if self.company == Company::Beside
            && let Err(error) = &result
            && error.raw_os_error() == Some(EBUSY)
        {
            self.pace.timer.set_at(monotonic_ns() + BUSY_NS)?;
            self.pace.deadline = Some(monotonic_ns() + BUSY_NS);
            return Ok(());
        }

        self.power.powered_off(result.is_ok());

        if let Err(error) = result {
            stilra_log::warn!("kms", "display power-off refused ({error}); showing black");
            return Ok(());
        }
        self.lit_since = None;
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
        state.trace.push(Event::Number("kms-power", 1));
        stilra_log::info!("kms", "display powered on");
    }

    /// Arms the repaint timer for `RETRY_NS` after a refused DPMS wake so recovery
    /// does not rely solely on DRM uevents. A monitor that is gone has its time to return
    /// from the first try on.
    pub(super) fn arm_wake_retry(&mut self) -> io::Result<()> {
        self.lit_since.get_or_insert(monotonic_ns());

        if let Some(at) = self.power.retry_at() {
            self.pace.timer.set_at(at)?;
            self.pace.deadline = Some(at);
        }
        Ok(())
    }
}

impl Session<'_> {
    /// The connectors changed: a wake or a resume that waits tries again in this pass.
    pub(super) fn power_uevent(&mut self) -> io::Result<()> {
        let waits = self.heads().any(|head| head.power.retry_at.is_some()) || self.wait.active();

        if !self.connectors.changed(self.poll) {
            return Ok(());
        }

        self.monitors.changed();

        if waits {
            wm_profile_report::frames::gauges::request(
                wm_profile_report::frames::gauges::OUTPUT_HOTPLUG,
            );
            self.wait.look_now();

            for head in self.heads_mut() {
                if head.power.retry_at.take().is_some() {
                    head.cancel_repaint()?;
                }
            }

            if self.wait.active() {
                self.head.cancel_repaint()?;
            }
        }
        Ok(())
    }
}
