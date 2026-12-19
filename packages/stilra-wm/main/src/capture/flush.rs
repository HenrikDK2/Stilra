use super::{
    CaptureEvent, Content, Session, StopReason, TOKEN,
    copy::Source,
    cursor,
    damage::FrameDamage,
    handoff::{self, Lender},
    main_copy::{copy_here, fail, trace_format, trace_idle},
    overlay::Overlay,
    target::Refused,
    underlay,
};

use crate::{
    state::{Output, State},
    trace::{Event, Trace},
};

use ext::ext_image_copy_capture_frame_v1::FailureReason;
use std::os::fd::AsFd;
use wayland_protocols::ext::image_copy_capture::v1::server as ext;

use wayland_server::Resource;

use stilra_sys::event::Poll;
use wm_core::layout::Rect;

impl State {
    /// Deliver every captured frame whose buffer has damage.
    ///
    /// Runs once per loop pass, after the frame was handed to the backend.
    pub(crate) fn flush_capture(&mut self) {
        self.release_unused_hdr_bytes();

        if !self.capture.active() {
            return;
        }

        self.flush_active_capture();
    }

    fn flush_active_capture(&mut self) {
        let bounds = Rect::new(0, 0, self.w, self.h);
        self.refresh_cursor_sprite();
        let locked = self.session_lock.locked();

        let pointer = (!locked)
            .then(|| cursor::sprite_rect(self.hover.position, bounds, &self.cursor))
            .flatten();
        let moved_ns = self.capture.pointer.update(pointer.as_ref());
        self.report_cursors(pointer.as_ref());
        self.flush_window_capture();

        // A direct-scanned frame is not in `State.frame`. Pending damage means the
        // frame lacks commits already imported into it, or predates capture mode.
        let composed =
            self.presented.is_none() && self.dirty.is_empty() && self.gpu_capture_ready();

        if composed {
            self.flush_streams(pointer.as_ref());
        }

        // PQ copies take no sprite or mask: excluded content turns them off per frame,
        // whatever was offered when the session started. A locked session reads none.
        let hdr_ready = composed
            && !locked
            && self.capture.exclude.is_empty()
            && self.capture.sessions.iter().any(Session::wants_hdr)
            && self.fill_hdr_bytes();

        let hdr = Source {
            frame: &self.capture.hdr_bytes,
            stride: self.w as usize * 4,
            pool: None,
            lease: None,
        };

        let output = Source {
            frame: &self.frame,
            stride: self.w as usize * 4,
            pool: self.pixel_pool.as_ref(),
            lease: None,
        };

        let sprite = Source {
            frame: &self.capture.sprite,
            stride: self.capture.sprite_size.0 as usize * 4,
            pool: None,
            lease: None,
        };

        let overlay = if locked {
            None
        } else {
            underlay::overlay(
                &self.capture.exclude,
                (&self.capture.underlay, self.gpu_composed()),
                &self.frame,
                self.w,
                self.desktop_pixel(),
            )
        };

        let mut failed = Vec::new();

        for session in &mut self.capture.sessions {
            if session.window.is_some() {
                continue;
            }

            let Some((bounds, output_hdr)) = capture_bounds(session, &self.outputs, bounds) else {
                failed.push(session.id);
                continue;
            };

            let (source, bounds, cursor, overlay) = match session.content {
                Content::Cursor => (
                    &sprite,
                    session.content.area(bounds, self.capture.sprite_size),
                    None,
                    None,
                ),
                Content::Output { .. } if !composed => continue,
                Content::Output { cursor } => {
                    let cursor = cursor.then_some(pointer.as_ref()).flatten();
                    let cursor = cursor
                        .filter(|placed| cursor::on_output(placed, bounds))
                        .cloned();
                    (&output, bounds, cursor, overlay.as_ref())
                }
            };

            let delivery = Delivery {
                source,
                bounds,
                cursor,
                overlay,
                // A locked session shows nothing to any capture, lock surface included.
                masked: locked,
                composed_ns: capture_time(session.content, self.capture.composed_ns, moved_ns),
                prepare_ns: 0,
                trace: &mut self.trace,
                poll: &self.dma_poll,
                lender: (session.content != Content::Cursor).then_some(Lender {
                    jobs: &mut self.capture.jobs,
                    idle_pages: &mut self.capture.idle_pages,
                    frame: &self.frame,
                    offset: 0,
                }),
                hdr: (hdr_ready && output_hdr).then_some(&hdr),
            };

            if deliver(session, delivery).is_err() {
                failed.push(session.id);
            }
        }

        for id in failed {
            self.stop_failed_session(id);
        }
    }

    /// Stop a session whose delivery failed: `stopped`, then the error stop reason.
    pub(crate) fn stop_failed_session(&mut self, id: u32) {
        if let Some(session) = self.capture.session_mut(id)
            && let Some(object) = &session.object
        {
            object.stopped();
        }

        self.end_capture(id, StopReason::Error);
    }

    /// A busy dma-buf target finished its reads, or worker copies finished:
    /// retry delivery on this loop pass and complete the copied frames.
    pub(crate) fn capture_fence_ready(&mut self) {
        self.capture_jobs_ready();

        for session in &mut self.capture.sessions {
            let ready = session.fence.as_ref().is_some_and(|fence| {
                stilra_sys_dmabuf::dmabuf::sync_file_ready(fence.as_fd()).unwrap_or(true)
            });

            if let (true, Some(fence)) = (ready, session.fence.take()) {
                let _ = self.dma_poll.unwatch(fence.as_fd());
            }
        }

        for stream in &mut self.capture.streams {
            let ready = stream.fence.as_ref().is_some_and(|fence| {
                stilra_sys_dmabuf::dmabuf::sync_file_ready(fence.as_fd()).unwrap_or(true)
            });

            if let (true, Some(fence)) = (ready, stream.fence.take()) {
                let _ = self.dma_poll.unwatch(fence.as_fd());
            }
        }
    }
}

fn capture_bounds(session: &Session, outputs: &[Output], bounds: Rect) -> Option<(Rect, bool)> {
    let Some((id, canvas)) = session.output else {
        return Some((bounds, false));
    };

    outputs
        .iter()
        .find(|output| output.id == id && output.canvas == canvas)
        .map(|output| (canvas, output.hdr))
}

fn capture_time(content: Content, composed_ns: u64, moved_ns: u64) -> u64 {
    let base = if composed_ns == 0 {
        stilra_sys::time::monotonic_ns()
    } else {
        composed_ns
    };

    // Frames showing the cursor are at least as new as its last move.
    if matches!(content, Content::Output { cursor: true } | Content::Cursor) {
        base.max(moved_ns)
    } else {
        base
    }
}

/// Main-loop context one session needs to deliver a frame.
pub(super) struct Delivery<'a> {
    pub(super) source: &'a Source<'a>,
    pub(super) bounds: Rect,
    /// Where the embedded cursor sprite goes, in source coordinates, unclipped;
    /// `None` without it.
    pub(super) cursor: Option<cursor::Placed>,
    /// Excluded content drawn over the copy; `None` without exclusions.
    pub(super) overlay: Option<&'a Overlay<'a>>,
    /// Fill the damaged pixels with black without reading the source.
    pub(super) masked: bool,
    pub(super) composed_ns: u64,
    /// Time spent preparing the source image (window composite), reported with the copy.
    pub(super) prepare_ns: u64,
    pub(super) trace: &'a mut Trace,
    pub(super) poll: &'a Poll,
    /// Hands the copy to the capture worker; `None` copies here.
    pub(super) lender: Option<Lender<'a>>,
    /// The output's PQ pixels for XRGB2101010 buffers; `None` when unavailable.
    pub(super) hdr: Option<&'a Source<'a>>,
}

impl<'a> Delivery<'a> {
    /// XRGB2101010 receives PQ pixels without a sprite, overlay or worker copy.
    fn use_hdr(&mut self) -> Option<()> {
        self.source = self.hdr?;
        self.cursor = None;
        self.overlay = None;
        self.lender = None;

        Some(())
    }
}

/// Fill the session's captured frame if it has damage. `Err` means the session must stop.
pub(super) fn deliver(session: &mut Session, delivery: Delivery<'_>) -> Result<(), ()> {
    if session.fence.is_some() || session.held || session.copying.is_some() {
        return Ok(());
    }

    let Some(frame) = &mut session.frame else {
        return Ok(());
    };

    if !frame.captured || !frame.object.is_alive() {
        return Ok(());
    }

    let Some(buffer) = frame.buffer.clone().filter(Resource::is_alive) else {
        fail(session, FailureReason::Unknown);
        return Ok(());
    };

    let crop = frame.crop;
    let wait_for_damage = frame.wait_for_damage;

    // The pointer image changed size after the frame was created: the client
    // reallocates from the new constraints.
    if session.content == Content::Cursor && crop != delivery.bounds {
        fail(session, FailureReason::BufferConstraints);
        return Ok(());
    }

    let index = match session.slot(&buffer, crop) {
        Ok(index) => index,
        Err(Refused::Constraints) => {
            fail(session, FailureReason::BufferConstraints);
            return Ok(());
        }
        Err(Refused::Unusable) => {
            fail(session, FailureReason::Unknown);
            return Ok(());
        }
    };

    trace_format(session, index, delivery.bounds, delivery.trace);

    let mut delivery = delivery;

    // Masked frames write zeros, black in XRGB2101010 too: no PQ source needed.
    if session.slots[index].hdr && !delivery.masked && delivery.use_hdr().is_none() {
        fail(session, FailureReason::BufferConstraints);
        return Ok(());
    }

    // The sprite as this buffer shows it: clipped to the crop, hotspot at its origin.
    let cursor = delivery.cursor.clone().map(|placed| {
        let clipped = placed.sprite.clip(crop);
        cursor::Draw { placed, clipped }
    });
    let draw = cursor.filter(|draw| !draw.clipped.is_empty());
    let wanted = draw.as_ref().map(cursor::Draw::drawn);

    let mut damage = if wait_for_damage {
        let mut damage = session.slots[index].damage;

        // Client damage is clipped to the output; a cursor sprite is smaller.
        if let Some(frame) = &session.frame {
            damage.merge(&frame.damage, crop);
        }

        damage
    } else {
        FrameDamage::full(crop)
    };

    if let Some(overlay) = delivery.overlay {
        overlay.expand(&mut damage);
    }

    cursor::track(&mut damage, session.slots[index].cursor, wanted);
    let damage = damage.within(crop);

    if damage.is_empty() {
        trace_idle(session, delivery.trace);

        if let Some(lender) = delivery.lender {
            handoff::defer_page_release(session, lender, delivery.poll);
        }

        return Ok(());
    }

    let target = &session.slots[index].target;

    match target.busy() {
        Ok(None) => {}
        Ok(Some(fence)) => {
            delivery.poll.watch(fence.as_fd(), TOKEN).map_err(|_| ())?;
            session.fence = Some(fence);
            delivery
                .trace
                .push(Event::Capture(CaptureEvent::Busy { id: session.id }));
            return Ok(());
        }
        Err(_) => {
            fail(session, FailureReason::Unknown);
            return Ok(());
        }
    }

    let job = handoff::Job {
        index,
        damage,
        masked: delivery.masked,
        draw,
        stride: delivery.source.stride,
        composed_ns: delivery.composed_ns,
        prepare_ns: delivery.prepare_ns,
    };

    match delivery.lender {
        Some(lender) if delivery.overlay.is_none() || delivery.masked => {
            handoff::submit(session, job, lender, delivery.poll)
        }
        _ => copy_here(session, &job, delivery),
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
