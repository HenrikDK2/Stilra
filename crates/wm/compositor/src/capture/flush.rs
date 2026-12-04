use super::{
    CaptureEvent, Session, StopReason, TOKEN,
    copy::{self, Source},
    damage::FrameDamage,
    session::{fail_frame, mark_finished},
    target::{Refused, XRGB8888},
};

use crate::{
    state::State,
    trace::{Event, Trace},
};

use std::os::fd::AsFd;
use wayland_protocols::ext::image_copy_capture::v1::server::{
    ext_image_copy_capture_frame_v1::{ExtImageCopyCaptureFrameV1, FailureReason},
    ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
};

use wayland_server::{
    Resource,
    protocol::{wl_output::Transform, wl_shm},
};

use wm_core::layout::Rect;
use wm_sys::event::Poll;

const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// DRM_FORMAT_MOD_LINEAR, the only dma-buf layout the CPU copy writes.
const LINEAR: u64 = 0;

impl State {
    /// Start an output capture session and advertise its buffer constraints.
    pub(crate) fn start_capture(&mut self, id: u32, object: ExtImageCopyCaptureSessionV1) {
        send_constraints(&object, self.w, self.h);
        self.capture.sessions.push(Session::new(id, object));
        self.trace
            .push(Event::Capture(CaptureEvent::Session { id }));

        // Recompose once: direct scanout and HDR surface paths switch to `State.frame`.
        self.dirty.add(self.bounds());
    }

    pub(crate) fn end_capture(&mut self, id: u32, reason: StopReason) {
        let Some(index) = self.capture.sessions.iter().position(|s| s.id == id) else {
            return;
        };

        let session = self.capture.sessions.remove(index);

        if let Some(frame) = session.frame.as_ref().filter(|frame| frame.captured) {
            fail_frame(&frame.object, FailureReason::Stopped);
        }

        if let Some(fence) = &session.fence {
            let _ = self.dma_poll.unwatch(fence.as_fd());
        }

        self.trace
            .push(Event::Capture(CaptureEvent::Stop { id, reason }));

        // Direct scanout and HDR output paths may resume.
        self.dirty.add(self.bounds());
    }

    /// Deliver every captured frame whose buffer has damage.
    ///
    /// Runs once per loop pass, after the frame was handed to the backend.
    pub(crate) fn flush_capture(&mut self) {
        // A direct-scanned frame is not in `State.frame`. Pending damage means the
        // frame lacks commits already imported into it, or predates capture mode.
        if !self.capture.active() || self.presented.is_some() || !self.dirty.is_empty() {
            return;
        }

        let source = Source {
            frame: &self.frame,
            stride: self.w as usize * 4,
            pool: self.pixel_pool.as_ref(),
        };

        let bounds = Rect::new(0, 0, self.w, self.h);
        let mut failed = Vec::new();

        for session in &mut self.capture.sessions {
            let delivery = Delivery {
                source: &source,
                bounds,
                composed_ns: self.capture.composed_ns,
                trace: &mut self.trace,
                poll: &self.dma_poll,
            };

            if deliver(session, delivery).is_err() {
                failed.push(session.id);
            }
        }

        for id in failed {
            if let Some(session) = self.capture.session_mut(id) {
                session.object.stopped();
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
struct Delivery<'a> {
    source: &'a Source<'a>,
    bounds: Rect,
    composed_ns: u64,
    trace: &'a mut Trace,
    poll: &'a Poll,
}

/// Fill the session's captured frame if it has damage. `Err` means the session must stop.
fn deliver(session: &mut Session, delivery: Delivery<'_>) -> Result<(), ()> {
    if session.fence.is_some() {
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

    let index = match session.slot(&buffer, delivery.bounds) {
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
    let mut damage = session.slots[index].damage;

    if let Some(frame) = &session.frame {
        damage.merge(&frame.damage);
    }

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

    if copy::run(delivery.source, damage.rects(), target).is_err() {
        fail(session, FailureReason::Unknown);
        return Ok(());
    }

    let copy_ns = wm_sys::time::monotonic_ns() - start;
    session.seq += 1;
    session.mark_used(index);

    if let Some(frame) = session.frame.take() {
        send_ready(&frame.object, &damage, delivery.composed_ns);
    }

    delivery.trace.push(Event::Capture(CaptureEvent::Frame {
        id: session.id,
        seq: session.seq,
        rects: damage.rects().len(),
        width: delivery.bounds.w,
        height: delivery.bounds.h,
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
        fail_frame(&frame.object, reason);
    }
}

fn send_ready(frame: &ExtImageCopyCaptureFrameV1, damage: &FrameDamage, composed_ns: u64) {
    if !mark_finished(frame) {
        return;
    }

    frame.transform(Transform::Normal);

    for rect in damage.rects() {
        frame.damage(rect.x, rect.y, rect.w, rect.h);
    }

    let seconds = composed_ns / NANOS_PER_SECOND;
    frame.presentation_time(
        (seconds >> 32) as u32,
        seconds as u32,
        (composed_ns % NANOS_PER_SECOND) as u32,
    );
    frame.ready();
}

fn send_constraints(session: &ExtImageCopyCaptureSessionV1, width: i32, height: i32) {
    session.buffer_size(width as u32, height as u32);
    session.shm_format(wl_shm::Format::Xrgb8888);

    if let Ok(device) = crate::handlers::linux_dmabuf::device_number()
        && device != 0
    {
        session.dmabuf_device(device.to_ne_bytes().to_vec());
    }

    session.dmabuf_format(u32::from_le_bytes(XRGB8888), LINEAR.to_ne_bytes().to_vec());
    session.done();
}
