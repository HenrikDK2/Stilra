//! Turning monitors on beside running ones, and off again.
use super::REPAINT;
use crate::backend::kms::Head;
use crate::backend::kms::Options;
use crate::backend::kms::Phase;
use crate::backend::kms::Plan;
use crate::backend::kms::Session;
use crate::backend::kms::Start as _;
use crate::backend::kms::devices::Devices;
use crate::backend::kms::head::Company;
use crate::backend::kms::plan::Result;
use crate::backend::kms::prepared::Prepared;
use crate::backend::kms::prepared::initial_request;
use crate::backend::kms::scanout::Retirement;
use crate::backend::kms::start::PreparedPlanes;
use crate::commit::dmabuf::release::DmabufReleaseStateOps as _;
use crate::handlers::session_lock::presented::display_unlit;
use crate::render::views::ViewsState as _;
use crate::session::notice::SessionNoticeState as _;
use crate::state::State;
use std::cell::RefCell;
use std::io;
use stilra_sys::time::monotonic_ns;
use stilra_sys_display::drm;
use wm_kms::heads::ladder;
use wm_kms::heads::off;
use wm_kms::plan::Wanted;
use wm_kms::plan::hdr::Request;

/// This long after its CRTC went off the driver has let go of the last picture of a monitor.
pub(super) const LETTING_GO_NS: u64 = 1_000_000_000;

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

/// What the driver may still read of a monitor that is turned off.
pub(super) struct Gone<'a> {
    /// Owns the framebuffers in memory of the CPU.
    head: Head<'a>,
    /// Those of client buffers and of the renderer.
    framebuffers: Vec<u32>,
    /// Those a change of its mode or colours replaced.
    replaced: Retirement,
}

impl Gone<'_> {
    pub(super) fn crtc(&self) -> u32 {
        self.head.plan.crtc
    }
}

impl Drop for Gone<'_> {
    fn drop(&mut self) {
        for fb in self.framebuffers.drain(..) {
            let _ = self.head.plan.card.remove_fb(fb);
        }

        self.replaced.free();
    }
}

impl<'a> Session<'a> {
    /// Prepares `plan`, at the best mode the driver accepts beside the running monitors. A
    /// refusal picks SDR, then the software cursor, before a lower mode.
    pub(super) fn ready(
        &self,
        plan: Plan,
        devices: &RefCell<Devices>,
        options: &mut Options,
        state: &mut State,
    ) -> Result<Ready> {
        let routes = self.routes(state);
        let taken: Vec<u32> = routes
            .iter()
            .flat_map(|route| route.overlays.clone())
            .collect();
        let (name, best) = (plan.name.clone(), plan.mode);
        let modes = plan.card.connector(plan.connector)?.modes;
        let find = |options: &Options, mode| {
            let wanted = Wanted {
                held: &routes,
                only: Some((plan.connector, mode)),
                ..Wanted::ONE
            };
            let found = devices.borrow().find(options, &plan.card, &wanted);
            found
                .map_err(|error| io::Error::other(error.to_string()))?
                .and_then(|mut found| found.lit.pop())
                .ok_or(io::Error::from(io::ErrorKind::NotFound))
        };
        let mut accepted = None;
        let mut accepts = |plan: Plan| test(plan).map(|prepared| accepted = Some(prepared));

        let (rung, mode) = ladder::climb_down(&ladder::ladder(&modes, best), |mode| {
            let mut plan = if same_mode(mode, &best) {
                plan.clone()
            } else {
                find(options, *mode)?
            };
            let Err(refused) = accepts(plan.clone()) else {
                return Ok(());
            };

            if plan.color.hdr.is_some() {
                plan = options.with_request(Request::Off, |options| find(options, *mode))?;

                if accepts(plan.clone()).is_ok() {
                    stilra_log::warn!("kms", output = name, "HDR rejected ({refused}); using SDR");
                    return Ok(());
                }
            }

            if plan.cursor.is_some() && accepts(plan.without_cursor()).is_ok() {
                stilra_log::warn!("kms", output = name, "cursor plane rejected ({refused})");
                return Ok(());
            }

            Err(refused)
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

    /// The monitor of `output` cannot go on; the others do. When all fail together, the last
    /// one goes dark and is tried again like a display that came back.
    pub(super) fn give_up(&mut self, output: u32, reason: &str, state: &mut State) -> Result<()> {
        let name = self.heads().find(|head| head.output == output);
        let name = name.map(|head| head.plan.name.clone()).unwrap_or_default();
        stilra_log::warn!("kms", output = name, "monitor turned off: {reason}");
        let tell = self.monitors.rests.failed(&name, reason, monotonic_ns());
        self.monitors.look = true;

        if self.others.is_empty() {
            self.lose_last(state)?;
            // It is there but refuses, so the next tries come ever later.
            self.wait.refused(monotonic_ns());
            self.arm_retry()?;
            return Ok(self.monitors.arm()?);
        }

        self.take_down(output, state);
        self.tell_desktop(Vec::new(), false, state);

        if tell {
            state.show_notice(&format!("{name}: {reason}"));
        }

        // As the next look finds it, which then has nothing to tell.
        self.monitors.dark.retain(|(dark, _)| *dark != name);
        self.monitors.dark.push((name, reason.to_owned()));
        self.monitors.dark.sort_unstable();

        // This runs while drawing: without it the loop could sleep through what is due.
        Ok(self.monitors.arm()?)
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
        let now = monotonic_ns();
        let (crtc, name) = (vec![head.plan.crtc], &head.plan.name);
        self.monitors.stops.add(crtc, name, now);
        let gone = state.in_view(output, |state| turn_off(head, state));
        state.drop_view(output);
        let until = now.saturating_add(LETTING_GO_NS);
        self.monitors.gone.push((until, gone));

        // The one that is left draws the whole desktop, and may block for a modeset.
        if self.others.is_empty() {
            self.head.company = Company::Alone;
        }

        self.divide_desktop(state);
    }

    /// Finds what the console or another session left running, which would hold hardware and
    /// a picture from before. Waits until every monitor shows its first frame.
    fn find_strays(&mut self) -> io::Result<()> {
        let shown = self.heads().all(|head| head.lit_since.is_some());

        if !self.monitors.strays || !shown || self.monitors.stops.next().is_some() {
            return Ok(());
        }

        self.monitors.strays = false;
        let strays = off::strays(&self.head.plan.card, &self.used_crtcs())?;

        if !strays.is_empty() {
            stilra_log::info!("kms", crtcs = strays, "turning off what nobody uses");
            let now = monotonic_ns();
            self.monitors.stops.add(strays, "left from before", now);
        }

        Ok(())
    }

    /// Whether any CRTC of the card may be on. Without an answer it may.
    fn shows_anything(&self) -> bool {
        self.monitors.stops.next().is_some()
            || off::strays(&self.head.plan.card, &[]).map_or(true, |on| !on.is_empty())
    }

    fn used_crtcs(&self) -> Vec<u32> {
        if self.waits_for_output() {
            return Vec::new();
        }

        self.heads().map(|head| head.plan.crtc).collect()
    }

    /// Turns off the CRTCs of monitors that are gone. A monitor that stays dark for lack of
    /// one gets another look then.
    pub(super) fn stop_crtcs(&mut self, state: &mut State) {
        if let Err(error) = self.find_strays() {
            stilra_log::warn!("kms", "what runs on the display: {error}");
        }

        if self.monitors.stops.next().is_none() {
            return;
        }

        let (card, used) = (self.head.plan.card.clone(), self.used_crtcs());

        let now = (monotonic_ns(), self.settled());

        if self.monitors.stops.step(&card, &used, now) {
            self.monitors.look |= !self.monitors.dark.is_empty();

            if self.waits_for_output()
                && self.monitors.last_gone.is_some()
                && !self.shows_anything()
            {
                display_unlit(state);
            }
        }
    }

    /// The last monitor is gone. Programs go on; the next one that is plugged in shows them.
    pub(super) fn lose_last(&mut self, state: &mut State) -> Result<()> {
        let head = &mut self.head;
        stilra_log::info!("kms", output = head.plan.name, "no monitor is left");
        let (crtc, name) = (vec![head.plan.crtc], &head.plan.name);
        self.monitors.stops.add(crtc, name, monotonic_ns());
        self.monitors.last_gone = Some(head.output);
        head.vblank.cancel(state);
        head.lit_since = None;

        if head.pending.take().is_some() {
            state.finish_dma_release();
        }

        self.wait_for_output(state)
    }
}

/// Everything `plan` needs, once the driver would take it.
fn test(plan: Plan) -> io::Result<Prepared> {
    let other = |error: Box<dyn std::error::Error>| io::Error::other(error.to_string());
    let prepared = Prepared::new(plan).map_err(other)?;
    let request = initial_request(&prepared.plan, &prepared.initial).map_err(other)?;
    request.commit(drm::TEST_ONLY | drm::ALLOW_MODESET, 0)?;

    Ok(prepared)
}

/// Whether a monitor shows the same with both.
pub(super) fn same_mode(one: &drm::Mode, other: &drm::Mode) -> bool {
    let timing = |mode: &drm::Mode| {
        let visible = (mode.hdisplay, mode.vdisplay);
        (visible, mode.clock, mode.htotal, mode.vtotal, mode.flags)
    };

    timing(one) == timing(other)
}

fn turn_off<'a>(mut head: Head<'a>, state: &mut State) -> Gone<'a> {
    // The CRTC goes off: there is no signalling left to restore.
    head.phase = Phase::Paused;

    // Nobody would read its timer any more.
    if let Err(error) = head.pace.timer.set_at(0) {
        stilra_log::warn!("kms", "repaint timer: {error}");
    }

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

    Gone {
        head,
        framebuffers,
        replaced: std::mem::take(&mut state.direct.retirement),
    }
}
