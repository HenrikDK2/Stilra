use super::{
    CaptureEvent, Content, Session, StopReason, TOKEN,
    copy::{self, Source},
    cursor,
    damage::FrameDamage,
    handoff::{self, Lender},
    overlay::Overlay,
    target::Refused,
    underlay,
};

use crate::{
    state::State,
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
        if !self.capture.active() {
            return;
        }

        let bounds = Rect::new(0, 0, self.w, self.h);
        self.refresh_cursor_sprite();
        let pointer = cursor::sprite_rect(self.host.position, bounds, &self.cursor);
        let moved_ns = self.capture.pointer.update(pointer.as_ref());
        self.report_cursors(pointer.as_ref());
        self.flush_window_capture();

        // A direct-scanned frame is not in `State.frame`. Pending damage means the
        // frame lacks commits already imported into it, or predates capture mode.
        let composed = self.presented.is_none() && self.dirty.is_empty();

        if composed {
            self.flush_streams(pointer.as_ref());
        }

        let hdr_ready = composed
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

        let sprite_size = self.capture.sprite_size;

        let sprite = Source {
            frame: &self.capture.sprite,
            stride: self.capture.sprite_size.0 as usize * 4,
            pool: None,
            lease: None,
        };

        let overlay = underlay::overlay(
            &self.capture.exclude,
            &self.capture.underlay,
            &self.frame,
            self.w,
        );

        let mut failed = Vec::new();

        for session in &mut self.capture.sessions {
            if session.window.is_some() {
                continue;
            }

            // Frames showing the cursor are at least as new as its last move.
            let shows_cursor = matches!(session.content, Content::Output { cursor: true });

            let composed_ns = if shows_cursor {
                self.capture.composed_ns.max(moved_ns)
            } else {
                self.capture.composed_ns
            };

            let (source, bounds, cursor, overlay) = match session.content {
                Content::Cursor => (
                    &sprite,
                    session.content.area(bounds, sprite_size),
                    None,
                    None,
                ),
                Content::Output { .. } if !composed => continue,
                Content::Output { cursor } => {
                    let cursor = pointer.clone().filter(|_| cursor);
                    (&output, bounds, cursor, overlay.as_ref())
                }
            };

            let delivery = Delivery {
                source,
                bounds,
                cursor,
                overlay,
                composed_ns,
                prepare_ns: 0,
                trace: &mut self.trace,
                poll: &self.dma_poll,
                lender: (session.content != Content::Cursor).then_some(Lender {
                    jobs: &mut self.capture.jobs,
                    frame: &self.frame,
                    offset: 0,
                }),
                hdr: hdr_ready.then_some(&hdr),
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
                stilra_sys::dmabuf::sync_file_ready(fence.as_fd()).unwrap_or(true)
            });

            if let (true, Some(fence)) = (ready, session.fence.take()) {
                let _ = self.dma_poll.unwatch(fence.as_fd());
            }
        }

        for stream in &mut self.capture.streams {
            let ready = stream.fence.as_ref().is_some_and(|fence| {
                stilra_sys::dmabuf::sync_file_ready(fence.as_fd()).unwrap_or(true)
            });

            if let (true, Some(fence)) = (ready, stream.fence.take()) {
                let _ = self.dma_poll.unwatch(fence.as_fd());
            }
        }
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

    // An XRGB2101010 buffer receives the PQ pixels: no sprite, mask or worker copy.
    let mut delivery = delivery;

    if session.slots[index].hdr {
        let Some(source) = delivery.hdr else {
            fail(session, FailureReason::BufferConstraints);
            return Ok(());
        };

        delivery.source = source;
        delivery.cursor = None;
        delivery.overlay = None;
        delivery.lender = None;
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
            handoff::release_idle_pages(session, lender, delivery.poll);
        }

        return Ok(());
    }

    let target = &session.slots[index].target;

    match target.busy() {
        Ok(None) => {}
        Ok(Some(fence)) => {
            delivery.poll.watch(fence.as_fd(), TOKEN).map_err(|_| ())?;
            session.fence = Some(fence);
            let id = session.id;
            delivery
                .trace
                .push(Event::Capture(CaptureEvent::Busy { id }));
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
        draw,
        stride: delivery.source.stride,
        composed_ns: delivery.composed_ns,
        prepare_ns: delivery.prepare_ns,
    };

    match delivery.lender {
        Some(lender) if delivery.overlay.is_none() => {
            handoff::submit(session, job, lender, delivery.poll)
        }
        _ => copy_here(session, &job, delivery),
    }
}

/// Copy on the main thread: cursor sessions and copies drawing excluded content.
fn copy_here(session: &mut Session, job: &handoff::Job, delivery: Delivery<'_>) -> Result<(), ()> {
    let index = job.index;
    let damage = &job.damage;
    let target = &session.slots[index].target;
    let start = stilra_sys::time::monotonic_ns();

    let copied = copy::run_then(delivery.source, damage.rects(), target, |target| {
        if let Some(overlay) = delivery.overlay {
            overlay.apply(target, damage.rects())?;
        }

        match &job.draw {
            Some(draw) => cursor::draw(delivery.source, target, draw),
            None => Ok(()),
        }
    });

    if copied.is_err() {
        fail(session, FailureReason::Unknown);
        return Ok(());
    }

    let copy_ns = stilra_sys::time::monotonic_ns() - start + delivery.prepare_ns;
    let crop = session.slots[index].crop;
    session.slots[index].cursor = job.draw.as_ref().map(cursor::Draw::drawn);
    session.seq += 1;
    session.mark_used(index);

    if let Some(frame) = session.frame.take() {
        let origin = Rect::new(crop.x, crop.y, 0, 0);
        let report = frame.wait_for_damage;
        frame
            .object
            .ready(damage, origin, report, delivery.composed_ns);
    }

    delivery.trace.push(Event::Capture(CaptureEvent::Frame {
        id: session.id,
        seq: session.seq,
        rects: damage.rects().len(),
        width: crop.w,
        height: crop.h,
        copy_ns,
        worker_ns: 0,
    }));

    Ok(())
}

fn trace_format(session: &mut Session, index: usize, bounds: Rect, trace: &mut Trace) {
    let kind = session.slots[index].target.kind();

    if session.format.replace(kind) == Some(kind) {
        return;
    }

    trace.push(Event::Capture(CaptureEvent::Format {
        id: session.id,
        kind,
        fourcc: session.content.fourcc(),
        width: bounds.w,
        height: bounds.h,
    }));
}

fn trace_idle(session: &mut Session, trace: &mut Trace) {
    let Some(frame) = &mut session.frame else {
        return;
    };

    if !frame.idle_traced {
        frame.idle_traced = true;
        trace.push(Event::Capture(CaptureEvent::Idle { id: session.id }));
    }
}

pub(super) fn fail(session: &mut Session, reason: FailureReason) {
    if let Some(frame) = session.frame.take() {
        frame.object.fail(reason);
    }
}
