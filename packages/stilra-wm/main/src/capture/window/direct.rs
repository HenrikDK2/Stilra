//! Direct protocol sessions over the shared off-screen window image.

use super::Window;
use super::buffer_bounds;
use super::find;
use crate::capture::ApplyExclusions as _;
use crate::capture::CaptureEvent;
use crate::capture::CaptureLifecycle as _;
use crate::capture::ComposeWindow as _;
use crate::capture::Content;
use crate::capture::HiddenWindowCapture as _;
use crate::capture::Session;
use crate::capture::StopReason;
use crate::capture::WindowIntake as _;
use crate::capture::copy::Source;
use crate::capture::cursor;
use crate::capture::flush::Delivery;
use crate::capture::flush::deliver;
use crate::capture::handoff::Lender;
use crate::capture::lifecycle::send_constraints;
use crate::capture::overlay::Overlay;
use crate::render::fill::FillState as _;
use crate::state::State;
use crate::trace::Event;
use wm_capture_model::Failed;

use wayland_protocols::ext::image_copy_capture::v1::server as ext;
use wm_core::layout::Rect;

/// What one pass over a window session found.
pub(crate) enum Pass {
    Live,
    Gone,
    Failed,
}

pub(crate) trait DirectWindowCapture {
    /// Start a session on the toplevel `surface` mapped as `generation`; stop it if gone.
    fn start_window_capture(
        &mut self,
        id: u32,
        object: ext::ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
        toplevel: (u32, u64),
        content: Content,
    );

    /// Deliver armed window frames with damage. Runs once per loop pass.
    fn flush_window_capture(&mut self);

    fn flush_window(&mut self, index: usize) -> Pass;

    /// Re-advertise constraints when the toplevel's buffer size changed.
    fn resize_window(&mut self, index: usize, root: usize);

    /// Composite the tree's new damage and deliver the armed frame. `Ok(true)`: frame sent.
    fn deliver_window(&mut self, index: usize, root: usize) -> Result<bool, Failed>;
}

impl DirectWindowCapture for State {
    fn start_window_capture(
        &mut self,
        id: u32,
        object: ext::ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
        (surface, generation): (u32, u64),
        content: Content,
    ) {
        let Some(root) = find(&self.surfaces, (surface, generation)) else {
            object.stopped();
            return;
        };

        let bounds = buffer_bounds(&self.surfaces[root]);
        send_constraints(&object, (bounds.w, bounds.h), content, false);

        let mut session = Session::new(id, Some(object), content);
        session.window = Some(Box::new(Window::new((surface, generation), bounds)));

        self.capture.sessions.push(session);
        self.trace
            .push(Event::Capture(CaptureEvent::ToplevelSession {
                id,
                surface,
                generation,
            }));

        self.mark_captured();
    }

    #[inline]
    fn flush_window_capture(&mut self) {
        let mut ended = Vec::new();

        for index in 0..self.capture.sessions.len() {
            if self.capture.sessions[index].window.is_none() {
                continue;
            }

            match self.flush_window(index) {
                Pass::Live => {}
                Pass::Gone => ended.push((index, StopReason::SourceGone)),
                Pass::Failed => ended.push((index, StopReason::Error)),
            }
        }

        // Stop newest first so earlier indices stay valid.
        for (index, reason) in ended.into_iter().rev() {
            let session = &self.capture.sessions[index];

            if let Some(object) = &session.object {
                object.stopped();
            }

            let id = session.id;
            self.end_capture(id, reason);
        }
    }

    fn flush_window(&mut self, index: usize) -> Pass {
        let session = &self.capture.sessions[index];
        let Some(window) = session.window.as_deref() else {
            return Pass::Live;
        };

        let Some(root) = find(&self.surfaces, window.key()) else {
            return Pass::Gone;
        };

        // The worker still owns a slot from the current buffer set.
        if session.copying.is_some() {
            return Pass::Live;
        }

        self.resize_window(index, root);
        let session = &mut self.capture.sessions[index];

        let armed = session
            .frame
            .as_ref()
            .filter(|frame| frame.captured && frame.object.is_alive())
            .map(|frame| frame.object.clone());

        let Some(armed) = armed else {
            return Pass::Live;
        };

        let delivered = match self.deliver_window(index, root) {
            Ok(delivered) => delivered,
            Err(Failed) => return Pass::Failed,
        };

        // A busy target produced no frame; the fence-ready pass delivers and presents.
        if self.capture.sessions[index].fence.is_some() {
            return Pass::Live;
        }

        self.pace_hidden(index, root, armed, delivered);

        Pass::Live
    }

    fn resize_window(&mut self, index: usize, root: usize) {
        let toplevel = &self.surfaces[root];
        let bounds = Rect::new(0, 0, toplevel.image.w, toplevel.image.h);
        let session = &mut self.capture.sessions[index];

        let Some(window) = session.window.as_deref_mut() else {
            return;
        };

        if bounds.w <= 0 || bounds.h <= 0 || bounds == window.bounds {
            return;
        }

        window.resize(bounds);

        if let Some(object) = &session.object {
            send_constraints(object, (bounds.w, bounds.h), session.content, false);
        }

        // Old buffers no longer match; the pending frame fails with buffer_constraints.
        session.slots.clear();
        session.format = None;

        if let Some(frame) = &mut session.frame {
            frame.crop = bounds;
        }
    }

    fn deliver_window(&mut self, index: usize, root: usize) -> Result<bool, Failed> {
        let mask = self.desktop_pixel();
        let session = &mut self.capture.sessions[index];
        let window = session.window.as_deref_mut().ok_or(Failed)?;
        let bounds = window.bounds;
        let members = window.members(&self.surfaces, root);

        if members.changed {
            session.damage(bounds);
        }

        // Covering or uncovering the window changes every pixel of every buffer.
        let mode = self
            .capture
            .exclude
            .mode(&self.surfaces[root], &self.surfaces);
        // A locked session shows no window content to any capture.
        let locked = self.session.lock.locked();

        let mode = if locked {
            Some(wm_core::config::ExcludeMode::Mask)
        } else {
            mode
        };

        let window = session.window.as_deref_mut().ok_or(Failed)?;

        if window.exclusion.cover_all(bounds, mode) {
            session.damage(bounds);
        }

        if !locked && members.readback_pending(&self.surfaces) {
            return Ok(false);
        }

        let window = session.window.as_deref_mut().ok_or(Failed)?;
        let toplevel = &self.surfaces[root];
        let start = stilra_sys::time::monotonic_ns();
        let image = window.prepare(&self.surfaces, &members, root, locked);
        let prepare_ns = stilra_sys::time::monotonic_ns() - start;
        let staging = std::mem::take(&mut window.staging);
        let exclusion = std::mem::take(&mut window.exclusion);
        let (pixels, offset, stride) = image.pixels(toplevel, &staging);

        let frame = if locked { &[] } else { &pixels[offset..] };

        let source = Source {
            frame,
            stride,
            pool: self.shm.pool.as_ref(),
            lease: None,
        };

        let overlay = Overlay {
            mask,
            restored: &exclusion.restored,
            covered: &exclusion.covered,
            underlay: &[],
            frame,
            stride,
        };

        // The sprite only while the pointer is over a non-excluded window on screen.
        let shows_cursor =
            !locked && mode.is_none() && session.content == Content::Output { cursor: true };
        let cursor = shows_cursor
            .then(|| {
                cursor::window_sprite(self.pointer.hover.position, toplevel, &self.pointer.cursor)
            })
            .flatten();

        let seq = session.seq;

        let delivery = Delivery {
            source: &source,
            bounds,
            cursor,
            overlay: (!exclusion.covered.is_empty()).then_some(&overlay),
            masked: locked,
            shown_ns: start,
            prepare_ns,
            trace: &mut self.trace,
            poll: &self.sync.poll,
            hdr: None,
            lender: Some(Lender {
                jobs: &mut self.capture.jobs,
                idle_pages: &mut self.capture.idle_pages,
                frame: pixels,
                offset,
            }),
        };

        let result = deliver(session, delivery);

        if let Some(window) = session.window.as_deref_mut() {
            window.staging = staging;
            window.exclusion = exclusion;
        }

        // A copy handed to the worker delivers the frame when it lands.
        result.map(|()| session.seq != seq || session.copying.is_some())
    }
}
