//! Capture session start and stop, and the buffer constraints a session advertises.

use super::Content;
use super::Formats;
use super::Session;
use super::StopReason;
use super::trace::CaptureEvent;
use crate::consent::ConsentState as _;
use crate::{CursorSessions as _, HdrCapture as _, WindowIntake as _};
use wm_links::panel_capture_hold::PanelCaptureHold as _;

use std::os::fd::AsFd;
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1::FailureReason;
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1;
use wm_state::State;
use wm_trace_model::Event;

use wayland_server::protocol::wl_shm;

/// DRM_FORMAT_MOD_LINEAR, the only dma-buf layout the CPU copy writes.
const LINEAR: u64 = 0;

pub trait CaptureLifecycle {
    /// Start a capture session and advertise its buffer constraints.
    ///
    /// A wlr-screencopy session has no session object: its frames announce their own buffers.
    fn start_capture(
        &mut self,
        id: u32,
        object: Option<ExtImageCopyCaptureSessionV1>,
        content: Content,
        output: Option<(u32, wm_core_api::layout::Rect)>,
    );

    /// Outputs came, went or moved: a capture of one that kept its size goes on from its new
    /// place on the canvas, any other capture of an output ends.
    fn captures_follow_outputs(&mut self);

    /// Stop a session whose delivery failed.
    fn stop_failed_session(&mut self, id: u32);

    /// `stopped`, then the end of the session.
    fn stop_session(&mut self, id: u32, reason: StopReason);

    fn end_capture(&mut self, id: u32, reason: StopReason);
}

impl CaptureLifecycle for State {
    fn start_capture(
        &mut self,
        id: u32,
        object: Option<ExtImageCopyCaptureSessionV1>,
        content: Content,
        output: Option<(u32, wm_core_api::layout::Rect)>,
    ) {
        let hdr = output.is_some_and(|(id, _)| {
            self.outputs
                .iter()
                .any(|output| output.id == id && output.hdr)
        }) && self.hdr_capture_available();

        if let Some(object) = &object {
            self.refresh_cursor_sprite();
            let bounds = output.map_or_else(|| self.bounds(), |(_, bounds)| bounds);
            let area = content.area(bounds, self.capture.sprite_size);
            send_constraints(object, (area.w, area.h), content, hdr);
        }

        let mut session = Session::new(id, object, content);
        session.output = output;

        if hdr {
            session.formats = Formats::SdrAndHdr;
        }

        self.capture.sessions.push(session);
        self.trace
            .push(Event::Capture(CaptureEvent::Session { id }));

        // Recompose once: direct scanout and HDR surface paths switch to `State.frame`.
        if content != Content::Cursor {
            self.capture.invalidate_frame();
            self.dirty
                .add(output.map_or_else(|| self.bounds(), |(_, bounds)| bounds));
        }
    }

    fn captures_follow_outputs(&mut self) {
        self.capture.invalidate_frame();
        let mut ended = Vec::new();

        for session in &mut self.capture.sessions {
            let Some((id, before)) = session.output else {
                continue;
            };
            let now = self.outputs.iter().find(|output| output.id == id);

            match now.map(|output| output.canvas) {
                Some(canvas) if (canvas.w, canvas.h) == (before.w, before.h) => {
                    session.move_output(canvas);
                }
                _ => ended.push(session.id),
            }
        }

        for id in ended {
            self.stop_session(id, StopReason::SourceGone);
        }
    }

    fn stop_failed_session(&mut self, id: u32) {
        self.stop_session(id, StopReason::Error);
    }

    fn stop_session(&mut self, id: u32, reason: StopReason) {
        if let Some(session) = self.capture.session_mut(id)
            && let Some(object) = &session.object
        {
            object.stopped();
        }

        self.end_capture(id, reason);
    }

    fn end_capture(&mut self, id: u32, reason: StopReason) {
        let Some(index) = self.capture.sessions.iter().position(|s| s.id == id) else {
            return;
        };

        let mut session = self.capture.sessions.remove(index);
        let reads_frame = session.reads_frame();

        if session.held {
            self.forget_dead_consents();
        }

        if session.is_sharing() {
            self.panel_capture_ended(id);
        }

        if session.window.is_some() {
            self.mark_captured();
        }

        if let Some(frame) = session.frame.as_ref().filter(|frame| frame.captured) {
            frame.object.fail(FailureReason::Stopped);
        }

        if let Some(fence) = session.fence.take()
            && let Err(error) = self.sync.poll.unwatch(fence.as_fd())
        {
            stilra_log::warn!("capture", "cannot unwatch a fence: {error}");
        }

        // Balance any in-flight `DMA_BUF_SYNC_START` after the worker finishes its
        // copy, and drop mapped capture targets off the main thread.
        let in_flight = session
            .copying
            .take()
            .and_then(|copy| session.slots.get(copy.index))
            .map(|slot| EndedTarget(slot.target.clone()));
        let targets: Vec<_> = session.slots.drain(..).map(|slot| slot.target).collect();
        if in_flight.is_some() || !targets.is_empty() {
            self.capture
                .jobs
                .release(&self.sync.poll, (in_flight, targets));
        }

        self.trace
            .push(Event::Capture(CaptureEvent::Stop { id, reason }));

        // Direct scanout and HDR output paths may resume; window and cursor
        // sessions never changed them.
        if reads_frame
            && let Some((id, _)) = session.output
            && let Some(output) = self.outputs.iter().find(|output| output.id == id)
        {
            self.dirty.add(output.canvas);
        }
    }
}

struct EndedTarget(std::sync::Arc<wm_capture::target::Target>);

impl Drop for EndedTarget {
    fn drop(&mut self) {
        if let Err(error) = self.0.end() {
            stilra_log::warn!("capture", "cannot end the target access: {error}");
        }
    }
}

pub fn send_constraints(
    session: &ExtImageCopyCaptureSessionV1,
    size: (i32, i32),
    content: Content,
    hdr: bool,
) {
    session.buffer_size(size.0 as u32, size.1 as u32);

    session.shm_format(match content {
        Content::Output { .. } => wl_shm::Format::Xrgb8888,
        Content::Cursor => wl_shm::Format::Argb8888,
    });

    if hdr {
        session.shm_format(wl_shm::Format::Xrgb2101010);
    }

    if let Ok(device) = wm_gpu::options::device_number()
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
