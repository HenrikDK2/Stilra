//! Named steps of one KMS frame: the early gate, the cursor path note and the bookkeeping.

use super::super::{CursorPlane, blobs::Blobs, plan::Plan, restore::ColorRestore};
use super::super::{Session, frame_trace, pacing, plan::Result, timing};
use super::paint_dumb;
use crate::{render::direct::PresentPath, state::State, trace::Event};
use stilra_sys::event::StallWatchdog;
use stilra_sys_display::drm;

impl Session<'_> {
    /// Whether this frame may proceed, with `(vrr enabled, vrr changed)`; `None` when
    /// nothing is to be drawn now (gated, waiting, or finished by a cursor-only commit).
    pub(super) fn frame_gate(&mut self, s: &mut State) -> Result<Option<(bool, bool)>> {
        s.discard_blanked_damage();

        if self.power_gate(s)? {
            return Ok(None);
        }

        if !self.retry_flip.ready(self.phase, self.due) || self.pending.is_some() || s.exit {
            return Ok(None);
        }

        // Without a flip, the watched render fence must retire the previous
        // GPU work before another frame can use or release its buffers.
        if self.retry_flip.pending()
            && s.render
                .gpu
                .as_ref()
                .is_some_and(|gpu| gpu.core.capture.holds_fence())
        {
            return Ok(None);
        }

        // The DDC white settled: signalling follows the renderer, once.
        if let Some(white) = s.take_max_fall_signal()
            && let Err(reason) = self.recommit_max_fall(white)
        {
            stilra_log::warn!("hdr", "MaxFALL for the DDC white deferred ({reason})");
        }

        let enabled = self.plan.vrr.enabled(pacing::vrr_wants(s));
        let changed = enabled != self.enabled;

        if self.vblank.pending() && (s.dirty.is_empty() || changed || pacing::may_tear(s)) {
            return Ok(None);
        }

        // The seat also moves on pointer warps and survives a VT switch.
        let position = (s.hover.position.0 as i32, s.hover.position.1 as i32);

        if (self.cursor.x, self.cursor.y) != position {
            (self.cursor.x, self.cursor.y) = position;
            self.cursor_moved |= s.cursor_motion_needs_frame();
        }

        self.note_cursor_image(&s.cursor);

        if !self.modeset && !changed {
            if s.dirty.is_empty()
                && !self.cursor_moved
                && (!s.pending_callbacks() || self.queue_vblank(s)?)
            {
                self.cancel_repaint()?;
                return Ok(None);
            }

            if !enabled && self.wait_for_repaint(s.seq.wrapping_add(1))? {
                return Ok(None);
            }
        }

        self.cancel_repaint()?;

        if !changed && self.cursor_only(s, enabled) && self.commit_cursor(s)? {
            return Ok(None);
        }

        if self.cursor_moved
            && stilra_trace::profile::enabled()
            && let Some(reason) = self.cursor_refusal(s, enabled)
        {
            crate::profile::motion::refused(reason);
        }

        Ok(Some((enabled, changed)))
    }

    /// Records which path draws the cursor this frame.
    pub(super) fn note_cursor_path(
        s: &mut State,
        seq: u64,
        plane: bool,
        (software, vulkan): (bool, bool),
    ) {
        let cpu_cursor = software && !(vulkan && s.cursor.pass.is_some());
        s.cursor.path = match (cpu_cursor, software) {
            (false, true) => "gpu-pass",
            (false, false) => "plane",
            _ => "cpu",
        };
        frame_trace::planes(seq, cpu_cursor, plane && !software);
        crate::profile::motion::cursor_path(match s.cursor.path {
            "plane" => crate::profile::motion::PATH_PLANE,
            "gpu-pass" => crate::profile::motion::PATH_GPU_PASS,
            _ => crate::profile::motion::PATH_CPU,
        });
    }

    /// Bookkeeping once a frame is committed.
    pub(super) fn finish_frame(
        &mut self,
        s: &mut State,
        (enabled, changed): (bool, bool),
        gpu: bool,
    ) -> Result<()> {
        if changed || self.modeset {
            s.trace.push(Event::Number("kms-vrr", u64::from(enabled)));
        }

        self.enabled = enabled;

        if self.modeset {
            self.modeset = false;
            self.power_woke(s);
            self.reconcile_inputs(s)?;
        }

        self.cursor_moved = false;
        s.trace_frame(Some(s.outputs[0].id), s.seq, true);
        timing::submit(s);
        self.pending = Some(s.seq);
        self.shown_gpu = gpu;

        if let Some(scanout) = &mut s.scanout {
            scanout.committed();
        }

        self.next ^= 1;

        Ok(())
    }

    /// Composes the frame into the next buffer: `(gpu, vulkan, software cursor)`.
    pub(super) fn compose_frame(
        &mut self,
        s: &mut State,
        input: Option<&mut wayland_server::Display<State>>,
        enabled: bool,
    ) -> Result<(bool, bool, bool)> {
        s.flush_before_compose(input)?;
        let compose = frame_trace::begin(s, enabled, || self.timing.predicted());
        let software = self.cursor_in_software(s);
        let allow =
            self.cursor_plane.is_some() && !software && self.buffers[self.next].matches_output(s);
        s.direct_target = if allow {
            |_| PresentPath::DirectCopy
        } else {
            |_| PresentPath::Compose
        };

        // A dma-buf presents directly only on the primary plane; a refused plane falls
        // back to copying it into the scanout buffer, which needs the same target.
        s.direct_dmabuf = allow && s.planes.is_some();
        s.prepare_present();
        let gpu = self.scan_out(s, software)?;
        let vulkan = gpu || paint_dumb(&mut self.buffers, self.next, self.cursor, s, software)?;

        drop(compose);

        // A GPU frame is ready once its fence signals; the flip event reports that time.
        if gpu {
            self.timing.compose_done(stilra_sys::time::monotonic_ns());
        } else {
            self.timing.frame_done(stilra_sys::time::monotonic_ns());
        }

        Ok((gpu, vulkan, software))
    }
}

/// Presents the preserved link when the plan allows it; `true` when the link was reused.
pub(super) fn link_reused(
    watchdog: &StallWatchdog,
    (plan, blobs): (&Plan, &Blobs),
    req: &drm::AtomicRequest,
    s: &mut State,
    seq: u64,
) -> bool {
    watchdog.restart();
    let presented = super::reuse::present(plan, blobs, req, seq);
    watchdog.restart();
    s.trace
        .push(Event::Number("kms-link-reused", u64::from(presented)));
    presented
}

/// Commits one atomic request (unless the link was reused) and reports the result to
/// the colour restore and the scanout state.
pub(super) fn commit_atomic(
    (watchdog, restore, plan): (&StallWatchdog, &mut ColorRestore, &Plan),
    state: &mut State,
    request: &drm::AtomicRequest,
    (seq, reused): (u64, bool),
) -> std::io::Result<()> {
    let result = if reused {
        Ok(())
    } else {
        // Give the blocking modeset and the work following it separate deadlines.
        watchdog.restart();
        let flags = drm::PAGE_FLIP_EVENT | drm::ALLOW_MODESET;
        let result = frame_trace::atomic(seq, false, || request.commit(flags, seq));
        watchdog.restart();
        result
    };
    restore.committed(&plan.color, &result);
    state.scanout_modeset(plan.crtc, &result);
    result
}

/// Clears the rejected cursor plane from each request.
pub(super) fn detach_cursor_plane(
    p: &CursorPlane,
    requests: [&mut drm::AtomicRequest; 2],
) -> Result<()> {
    for request in requests {
        request.set(p.id, &p.fb, 0)?;
        request.set(p.id, &p.crtc, 0)?;
    }

    Ok(())
}
