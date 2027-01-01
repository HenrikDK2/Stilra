//! Named steps of one KMS frame: the early gate, the cursor path note and the bookkeeping.

use super::super::Head;
use super::super::Phase;
use super::super::blobs::Blobs;
use super::super::cursor::CursorPlane;
use super::super::frame_trace;
use super::super::head::Company;
use super::super::pacing;
use super::super::plan::Plan;
use super::super::plan::Result;
use super::super::power::BUSY_NS;
use super::super::restore::ColorRestore;
use super::super::timing;
use super::paint_dumb;
use super::reuse::Link;
use crate::backend::kms::buffer::BufferPaint;
use crate::backend::kms::scanout::retirement::scanout_modeset;
use crate::commit::dmabuf::release::DmabufReleaseStateOps as _;
use crate::render::animation::login::AnimationLoginState as _;
use crate::render::animation::login::report::LoginReportState as _;
use crate::render::direct::PresentPath;
use crate::render::frame_callbacks::FrameCallbacksState as _;
use crate::render::gpu::capture::CaptureStateOps as _;
use crate::render::views::frame::ViewsFrameState as _;
use crate::render::white_ease::WhiteEaseState as _;
use crate::state::State;
use crate::state::pass::PassState as _;
use crate::trace::Event;
use crate::trace::TraceState as _;
use stilra_sys::event::StallWatchdog;
use stilra_sys_display::drm;

/// Whether the login keeps the last picture on the plane: the greeter's own
/// while the greeter ends, or its copy until the wallpaper maps, briefly. `pace`
/// then wakes the loop when the wait ends.
fn held_by_login(state: &mut State, pace: &mut pacing::Pace, now: u64) -> std::io::Result<bool> {
    let Some(until) = state.login_hold(now) else {
        return Ok(false);
    };

    if pace.deadline.is_none() {
        pace.timer.set_at(until)?;
        pace.deadline = Some(until);
    }

    Ok(true)
}

impl Head<'_> {
    /// Whether this frame may proceed, with `(vrr enabled, vrr changed)`; `None` when
    /// nothing is to be drawn now (gated, waiting, or finished by a cursor-only commit).
    pub(super) fn frame_gate(&mut self, state: &mut State) -> Result<Option<(bool, bool)>> {
        if self.power_gate(state)? || self.phase == Phase::Paused {
            state.release_without_frame();
            return Ok(None);
        }

        if !self.retry_flip.ready(self.phase, self.pace.due)
            || (self.modeset && stilra_sys::time::monotonic_ns() < self.busy_until)
            || self.pending.is_some()
            || state.session.exit
        {
            return Ok(None);
        }

        if held_by_login(state, &mut self.pace, stilra_sys::time::monotonic_ns())? {
            return Ok(None);
        }

        // Without a flip, the watched render fence must retire the previous
        // GPU work before another frame can use or release its buffers.
        if self.retry_flip.pending()
            && state
                .render
                .gpu
                .as_ref()
                .is_some_and(|gpu| gpu.core.capture.holds_fence())
        {
            return Ok(None);
        }

        // The brightness ease settled: signalling follows the renderer once.
        if let Some(white) = state.take_max_fall_signal()
            && let Err(reason) = self.recommit_max_fall(white)
        {
            stilra_log::warn!(
                "hdr",
                "MaxFALL for the brightness change deferred ({reason})"
            );
        }

        if !self.sync_crtc_color(state) {
            return Ok(None);
        }

        let enabled = self.plan.vrr.enabled(pacing::vrr_wants(state));
        let changed = enabled != self.vrr.enabled;

        if self.vblank.pending()
            && (state.dirty.is_empty() || changed || self.may_tear(state, enabled))
        {
            return Ok(None);
        }

        self.pointer.follow(state);
        self.note_cursor_image(&state.pointer.cursor);

        if !self.modeset && !changed {
            if state.dirty.is_empty() && !self.pointer.moved {
                let Some(check) = state.pending_callback_check() else {
                    self.cancel_repaint()?;
                    return Ok(None);
                };

                if self.queue_vblank(state, check)? {
                    self.cancel_repaint()?;
                    return Ok(None);
                }
            }

            if !self.may_tear(state, enabled)
                && self.wait_for_repaint(state.clock.seq.wrapping_add(1))?
            {
                return Ok(None);
            }
        }

        if state.gpu_taken(self.poll) {
            return Ok(None);
        }

        self.cancel_repaint()?;

        if !changed && self.cursor_only(state, enabled) && self.commit_cursor(state)? {
            return Ok(None);
        }

        if self.pointer.moved
            && stilra_trace::profile::enabled()
            && let Some(reason) = self.cursor_refusal(state, enabled)
        {
            crate::profile::motion::refused(reason);
        }

        Ok(Some((enabled, changed)))
    }

    /// Tries again later when the driver still works on the last change of this monitor.
    pub(super) fn put_off(&mut self, state: &mut State, error: &std::io::Error) -> Result<bool> {
        let busy = self.modeset
            && self.company == Company::Beside
            && error.raw_os_error() == Some(frame_trace::EBUSY);

        if busy {
            self.retry_repaint(state)?;
            // Composing the picture again at every refresh would not help the driver.
            self.busy_until = stilra_sys::time::monotonic_ns() + BUSY_NS;
            self.pace.timer.set_at(self.busy_until)?;
            self.pace.deadline = Some(self.busy_until);
        }

        Ok(busy)
    }

    /// Records which path draws the cursor this frame.
    pub(super) fn note_cursor_path(
        state: &mut State,
        seq: u64,
        plane: bool,
        (software, vulkan): (bool, bool),
    ) {
        let cpu_cursor = software && !(vulkan && state.pointer.cursor.pass.is_some());
        state.pointer.cursor.path = match (cpu_cursor, software) {
            (false, true) => "gpu-pass",
            (false, false) => "plane",
            _ => "cpu",
        };
        frame_trace::planes(seq, cpu_cursor, plane && !software);
        crate::profile::motion::cursor_path(match state.pointer.cursor.path {
            "plane" => crate::profile::motion::PATH_PLANE,
            "gpu-pass" => crate::profile::motion::PATH_GPU_PASS,
            _ => crate::profile::motion::PATH_CPU,
        });
    }

    /// Bookkeeping once a frame is committed.
    pub(super) fn finish_frame(
        &mut self,
        state: &mut State,
        (enabled, changed): (bool, bool),
        gpu: bool,
    ) {
        if changed || self.modeset {
            state
                .trace
                .push(Event::Number("kms-vrr", u64::from(enabled)));
        }

        self.vrr.enabled = enabled;
        state.login_frame_composed(self.output, stilra_sys::time::monotonic_ns());

        if self.modeset {
            self.modeset = false;
            self.lit_since = Some(stilra_sys::time::monotonic_ns());
            self.power_woke(state);
        }

        self.pointer.moved = false;
        state.trace_frame(Some(state.drawn_output().id), state.clock.seq, true);
        timing::submit_composed(state);
        self.pending = Some(state.clock.seq);
        self.shown.gpu = gpu;
        let dumb = !gpu && !self.shown.client;
        super::super::buffer::Record::presented(&mut self.buffers, self.next, dumb);

        if let Some(scanout) = &mut state.direct.scanout {
            scanout.committed();
        }

        self.next ^= 1;
    }

    /// [`Self::compose_frame`], or `None` while the driver has no memory for the buffer.
    pub(super) fn compose_or_wait(
        &mut self,
        state: &mut State,
        input: Option<&mut wayland_server::Display<State>>,
        enabled: bool,
    ) -> Result<Option<(bool, bool, bool)>> {
        match self.compose_frame(state, input, enabled) {
            Err(error) if error.is::<super::dumb::NoBuffer>() => {
                if !std::mem::replace(&mut self.no_buffer, true) {
                    stilra_log::warn!("kms", "waiting to draw: {error}");
                }

                self.clips.committed(&self.plan.card, false);
                self.retry_repaint(state)?;
                Ok(None)
            }
            frame => {
                self.no_buffer = false;
                frame.map(Some)
            }
        }
    }

    /// Composes the frame into the next buffer: `(gpu, vulkan, software cursor)`.
    fn compose_frame(
        &mut self,
        state: &mut State,
        input: Option<&mut wayland_server::Display<State>>,
        enabled: bool,
    ) -> Result<(bool, bool, bool)> {
        state.flush_before_compose(input)?;
        state.capture.times.aims_for(self.pace.timing.predicted());
        let compose = frame_trace::begin(state, enabled, || self.pace.timing.predicted());
        let software = self.cursor_in_software(state);
        let allow = self.pointer.plane.is_some()
            && !software
            && self.buffers[self.next].matches_output(state);
        state.direct.shm_path = if allow {
            PresentPath::DirectCopy
        } else {
            PresentPath::Compose
        };

        // A dma-buf presents directly only on the primary plane; a refused plane falls
        // back to copying it into the scanout buffer, which needs the same target.
        state.direct.cpu_dmabuf = allow && state.direct.planes.is_some();
        state.prepare_present();
        let gpu = self.scan_out(state, software)?;
        let software = software || self.cursor_in_software(state) || state.scanout_cursor_refused();
        let vulkan = gpu
            || paint_dumb(
                &mut self.buffers,
                self.next,
                self.pointer.rect,
                state,
                (&self.plan, software, &mut self.clips),
            )?;

        drop(compose);

        // A GPU frame is ready once its fence signals; the flip event reports that time.
        if gpu {
            self.pace
                .timing
                .compose_done(stilra_sys::time::monotonic_ns());
        } else {
            self.pace
                .timing
                .frame_done(stilra_sys::time::monotonic_ns());
        }

        Ok((gpu, vulkan, software))
    }
}

/// Presents the preserved link when the plan allows it. Asked only for a `modeset`.
pub(super) fn reuse_link(
    (watchdog, company, modeset): (&StallWatchdog, Company, bool),
    (plan, blobs): (&Plan, &Blobs),
    req: &drm::AtomicRequest,
    state: &mut State,
    seq: u64,
) -> Link {
    if !modeset {
        return Link::NeedsModeset;
    }

    watchdog.restart();
    let link = super::reuse::present(plan, blobs, req, (seq, company.queue()));
    watchdog.restart();
    state.trace.push(Event::Number(
        "kms-link-reused",
        u64::from(link == Link::Kept),
    ));
    link
}

/// Commits one atomic request (unless the live link took it) and reports the result to
/// the colour restore and the scanout state.
pub(super) fn commit_atomic(
    (watchdog, restore, plan, company): (&StallWatchdog, &mut ColorRestore, &Plan, Company),
    state: &mut State,
    request: &drm::AtomicRequest,
    (seq, link): (u64, Link),
) -> std::io::Result<()> {
    let result = match link {
        Link::Kept => Ok(()),
        Link::Busy => Err(std::io::Error::from_raw_os_error(frame_trace::EBUSY)),
        Link::NeedsModeset => {
            // Give the blocking modeset and the work following it separate deadlines.
            watchdog.restart();
            let flags = drm::PAGE_FLIP_EVENT | drm::ALLOW_MODESET | company.queue();
            let result = frame_trace::atomic(seq, false, || request.commit(flags, seq));
            watchdog.restart();
            result
        }
    };
    restore.committed(&plan.color, &result);

    // A queued one keeps the old framebuffers on screen until the flip.
    if company == Company::Alone {
        scanout_modeset(state, plan.crtc, &result);
    }

    result
}

/// Clears the rejected cursor plane from each request.
pub(super) fn detach_cursor_plane(
    plane: &CursorPlane,
    requests: [&mut drm::AtomicRequest; 2],
) -> Result<()> {
    for request in requests {
        request.set(plane.id, &plane.fb, 0)?;
        request.set(plane.id, &plane.crtc, 0)?;
    }

    Ok(())
}

#[cfg(feature = "unit-tests")]
mod tests;
