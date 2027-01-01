//! Stream ends and ring delivery: what the capture worker and capture ops call,
//! so that neither names the protocol handlers.

use crate::capture::hdr_stream::XR30;
use crate::capture::ring::Ring;
use crate::capture::{CaptureEvent, StopReason, Stream, WindowIntake as _};
use crate::state::State;
use crate::state::access::AccessState as _;
use crate::trace::Event;
use crate::window_management::panel_capture::PanelCaptureLive as _;
use std::os::fd::AsFd;
use wayland_server::Resource;
use wayland_server::backend::ClientId;
use wm_capture_model::share::session_end::{fail_pending, protocol_reason};

pub(crate) trait ShareStreams {
    /// Stop every stream of `client` that `filter` selects.
    fn stop_client_streams(&mut self, client: &ClientId, filter: impl Fn(&Stream) -> bool);

    /// Stop a stream wm ends: fail pending captures, then send `stopped`.
    fn stop_stream(&mut self, id: u32, reason: StopReason);

    /// Remove a stream; its pool turns inert and pending captures get `capture_failed(stale)`.
    fn end_stream(&mut self, id: u32, reason: StopReason) -> Option<Stream>;

    /// The worker allocated the ring of pool `pool_id`: send its slots and `done`.
    fn pool_allocated(&mut self, id: u32, pool_id: u32, ring: Option<Ring>);
}

impl ShareStreams for State {
    fn stop_client_streams(&mut self, client: &ClientId, filter: impl Fn(&Stream) -> bool) {
        while let Some(id) = self
            .capture
            .streams
            .iter()
            .find(|stream| stream.owner == *client && filter(stream))
            .map(|stream| stream.id)
        {
            self.stop_stream(id, StopReason::Client);
        }
    }

    fn stop_stream(&mut self, id: u32, reason: StopReason) {
        if let Some(stream) = self.end_stream(id, reason) {
            stream.object.stopped(protocol_reason(reason));
        }
    }

    fn end_stream(&mut self, id: u32, reason: StopReason) -> Option<Stream> {
        let index = self.capture.streams.iter().position(|s| s.id == id)?;
        let mut stream = self.capture.streams.remove(index);

        let window = stream.window.take();

        if window.is_some() {
            self.mark_captured();
        }

        fail_pending(&mut stream);

        // Unmapping slot or window pixels runs on the capture worker.
        let ring = stream.ring.take();
        self.capture.jobs.release(&self.sync.poll, (ring, window));

        if stream.traced() {
            self.panel_capture_ended(id);
            self.trace
                .push(Event::Capture(CaptureEvent::Stop { id, reason }));
        }

        // Direct scanout and HDR output paths may resume.
        self.dirty.add(self.bounds());

        Some(stream)
    }

    fn pool_allocated(&mut self, id: u32, pool_id: u32, ring: Option<Ring>) {
        let Some(stream) = self.capture.stream_mut(id) else {
            self.capture.jobs.release(&self.sync.poll, ring);
            return;
        };

        let current = stream
            .allocating
            .as_ref()
            .is_some_and(|pool| pool.id().protocol_id() == pool_id);

        if !current {
            self.capture.jobs.release(&self.sync.poll, ring);
            return;
        }

        let pool = stream.allocating.take().expect("checked above");

        let Some(mut ring) = ring else {
            pool.alloc_failed();
            return;
        };

        let fourcc = ring.fourcc;

        if fourcc == XR30 && !stream.pq_offered {
            pool.alloc_failed();
            self.capture.jobs.release(&self.sync.poll, Some(ring));
            return;
        }

        let (width, height) = (ring.width as u32, ring.height as u32);
        let with_dmabuf = ring.slots.iter().any(|slot| slot.dmabuf.is_some());

        // The previous pool turns inert; its pending captures fail.
        fail_pending(stream);
        let previous = stream.ring.take();

        // A fence on an old slot no longer holds delivery back; closing it unwatches it.
        stream.fence = None;

        for (index, slot) in ring.slots.iter().enumerate() {
            pool.slot_memfd(
                index as u32,
                slot.file.as_fd(),
                0,
                ring.stride as u32,
                ring.size as u32,
            );

            // One plane: the dma-buf wraps the same pages as the memfd.
            if let Some(dmabuf) = &slot.dmabuf {
                pool.slot_dmabuf(index as u32, 0, dmabuf.as_fd(), 0, ring.stride as u32);
            }
        }

        pool.done(fourcc, 0, 0, width, height);
        ring.damage_all();
        stream.ring = Some(ring);
        stream.renegotiated = false;
        stream.pool = Some(pool);

        let traced = stream.traced();
        let previous_pq = previous.as_ref().is_some_and(|ring| ring.fourcc == XR30);
        self.capture.jobs.release(&self.sync.poll, previous);

        if previous_pq != (fourcc == XR30) {
            self.capture.invalidate_frame();
            self.dirty.add(self.bounds());
        }

        if traced {
            self.trace.push(Event::Capture(CaptureEvent::Format {
                id,
                kind: if with_dmabuf {
                    crate::capture::Kind::Dmabuf
                } else {
                    crate::capture::Kind::Shm
                },
                fourcc: fourcc.to_le_bytes(),
                width: width as i32,
                height: height as i32,
            }));
        }
    }
}
