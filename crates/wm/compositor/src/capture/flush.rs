use super::{
    CaptureEvent, Content, Session, StopReason, TOKEN,
    copy::{self, Source},
    cursor,
    damage::FrameDamage,
    overlay::Overlay,
    target::Refused,
    underlay,
};

use crate::{
    state::State,
    trace::{Event, Trace},
};

use std::os::fd::AsFd;
use wayland_protocols::ext::image_copy_capture::v1::server::{
    ext_image_copy_capture_frame_v1::FailureReason,
    ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
};

use wayland_server::{Resource, protocol::wl_shm};

use wm_core::layout::Rect;
use wm_sys::event::Poll;

/// DRM_FORMAT_MOD_LINEAR, the only dma-buf layout the CPU copy writes.
const LINEAR: u64 = 0;

impl State {
    /// Start a capture session and advertise its buffer constraints.
    ///
    /// A wlr-screencopy session has no session object: its frames announce their own buffers.
    pub(crate) fn start_capture(
        &mut self,
        id: u32,
        object: Option<ExtImageCopyCaptureSessionV1>,
        content: Content,
    ) {
        if let Some(object) = &object {
            let area = content.area(self.bounds());
            send_constraints(object, (area.w, area.h), content);
        }

        self.capture
            .sessions
            .push(Session::new(id, object, content));
        self.trace
            .push(Event::Capture(CaptureEvent::Session { id }));

        // Recompose once: direct scanout and HDR surface paths switch to `State.frame`.
        if content != Content::Cursor {
            self.dirty.add(self.bounds());
        }
    }

    pub(crate) fn end_capture(&mut self, id: u32, reason: StopReason) {
        let Some(index) = self.capture.sessions.iter().position(|s| s.id == id) else {
            return;
        };

        let session = self.capture.sessions.remove(index);
        let reads_frame = session.reads_frame();

        if session.window.is_some() {
            self.mark_captured();
        }

        if let Some(frame) = session.frame.as_ref().filter(|frame| frame.captured) {
            frame.object.fail(FailureReason::Stopped);
        }

        if let Some(fence) = &session.fence {
            let _ = self.dma_poll.unwatch(fence.as_fd());
        }

        self.trace
            .push(Event::Capture(CaptureEvent::Stop { id, reason }));

        // Direct scanout and HDR output paths may resume; window and cursor
        // sessions never changed them.
        if reads_frame {
            self.dirty.add(self.bounds());
        }
    }

    /// Deliver every captured frame whose buffer has damage.
    ///
    /// Runs once per loop pass, after the frame was handed to the backend.
    pub(crate) fn flush_capture(&mut self) {
        if !self.capture.active() {
            return;
        }

        let bounds = Rect::new(0, 0, self.w, self.h);
        let pointer = cursor::sprite_rect(self.host.position, bounds);
        let moved_ns = self.capture.pointer.update(pointer);
        self.report_cursors(pointer);
        self.flush_window_capture();

        // A direct-scanned frame is not in `State.frame`. Pending damage means the
        // frame lacks commits already imported into it, or predates capture mode.
        let composed = self.presented.is_none() && self.dirty.is_empty();

        if composed {
            self.flush_streams();
        }

        let output = Source {
            frame: &self.frame,
            stride: self.w as usize * 4,
            pool: self.pixel_pool.as_ref(),
        };

        let sprite = Source {
            frame: &cursor::SPRITE,
            stride: cursor::STRIDE,
            pool: None,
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
                Content::Cursor => (&sprite, session.content.area(bounds), None, None),
                Content::Output { .. } if !composed => continue,
                Content::Output { cursor } => {
                    let cursor = pointer.filter(|_| cursor);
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
            };

            if deliver(session, delivery).is_err() {
                failed.push(session.id);
            }
        }

        for id in failed {
            if let Some(session) = self.capture.session_mut(id)
                && let Some(object) = &session.object
            {
                object.stopped();
            }

            self.end_capture(id, StopReason::Error);
        }
    }

    /// A busy dma-buf target finished its reads: retry delivery on this loop pass.
    pub(crate) fn capture_fence_ready(&mut self) {
        for session in &mut self.capture.sessions {
            let ready = session.fence.as_ref().is_some_and(|fence| {
                wm_sys::dmabuf::sync_file_ready(fence.as_fd()).unwrap_or(true)
            });

            if let (true, Some(fence)) = (ready, session.fence.take()) {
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
    pub(super) cursor: Option<Rect>,
    /// Excluded content drawn over the copy; `None` without exclusions.
    pub(super) overlay: Option<&'a Overlay<'a>>,
    pub(super) composed_ns: u64,
    /// Time spent preparing the source image (window composite), reported with the copy.
    pub(super) prepare_ns: u64,
    pub(super) trace: &'a mut Trace,
    pub(super) poll: &'a Poll,
}

/// Fill the session's captured frame if it has damage. `Err` means the session must stop.
pub(super) fn deliver(session: &mut Session, delivery: Delivery<'_>) -> Result<(), ()> {
    if session.fence.is_some() || session.held {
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

    // The sprite as this buffer shows it: clipped to the crop, hotspot at its origin.
    let cursor = delivery.cursor.map(|sprite| (sprite, sprite.clip(crop)));
    let wanted = cursor
        .map(|(_, clipped)| clipped)
        .filter(|clipped| !clipped.is_empty());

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

    let start = wm_sys::time::monotonic_ns();

    let copied = copy::run_then(delivery.source, damage.rects(), target, |target| {
        if let Some(overlay) = delivery.overlay {
            overlay.apply(target, damage.rects())?;
        }

        match (cursor, wanted) {
            (Some((sprite, _)), Some(clipped)) => cursor::draw(target, sprite, clipped),
            _ => Ok(()),
        }
    });

    if copied.is_err() {
        fail(session, FailureReason::Unknown);
        return Ok(());
    }

    let copy_ns = wm_sys::time::monotonic_ns() - start + delivery.prepare_ns;
    session.slots[index].cursor = wanted;
    session.seq += 1;
    session.mark_used(index);

    if let Some(frame) = session.frame.take() {
        let origin = Rect::new(crop.x, crop.y, 0, 0);
        let report = frame.wait_for_damage;
        frame
            .object
            .ready(&damage, origin, report, delivery.composed_ns);
    }

    delivery.trace.push(Event::Capture(CaptureEvent::Frame {
        id: session.id,
        seq: session.seq,
        rects: damage.rects().len(),
        width: crop.w,
        height: crop.h,
        copy_ns,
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

fn fail(session: &mut Session, reason: FailureReason) {
    if let Some(frame) = session.frame.take() {
        frame.object.fail(reason);
    }
}

pub(super) fn send_constraints(
    session: &ExtImageCopyCaptureSessionV1,
    size: (i32, i32),
    content: Content,
) {
    session.buffer_size(size.0 as u32, size.1 as u32);

    session.shm_format(match content {
        Content::Output { .. } => wl_shm::Format::Xrgb8888,
        Content::Cursor => wl_shm::Format::Argb8888,
    });

    if let Ok(device) = crate::handlers::linux_dmabuf::device_number()
        && device != 0
    {
        session.dmabuf_device(device.to_ne_bytes().to_vec());
    }

    session.dmabuf_format(
        u32::from_le_bytes(content.fourcc()),
        LINEAR.to_ne_bytes().to_vec(),
    );
    session.done();
}
