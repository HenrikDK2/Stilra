//! Toplevel capture source: one window's surface tree, live while covered or hidden.
//!
//! Damage comes from the tree's commits, not from composed output damage, and the
//! frame is composited from surface pixels after the display frame was handed to
//! the backend, so window capture adds nothing to the display path.
//! Behavior: `docs/phase1.md` `## Screen sharing` and `## Presentation feedback`.

#[path = "window_composite.rs"]
mod composite;
#[path = "window_hidden.rs"]
mod hidden;
#[path = "window_damage.rs"]
mod intake;
#[path = "window_tree.rs"]
mod tree;

use super::{
    CaptureEvent, Content, FrameObject, Session, StopReason,
    copy::Source,
    cursor,
    damage::FrameDamage,
    exclude::Layout,
    flush::{Delivery, deliver},
    handoff::Lender,
    lifecycle::send_constraints,
    overlay::Overlay,
};

use crate::{
    state::{PixelStorage, State},
    trace::Event,
};

use composite::{Canvas, FrameSpan, Image, single_image};
use tree::Members;
use wayland_protocols::ext::image_copy_capture::v1::server as ext;
use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Toplevel source state of one capture session.
pub(crate) struct Window {
    surface: u32,
    generation: u64,
    /// Window size at the origin, as last advertised by `buffer_size`.
    bounds: Rect,
    /// Placement fingerprint of the last composite (`Members::layout`).
    layout: u64,
    /// Tree damage not yet composited into `staging`.
    fresh: FrameDamage,
    /// Composited window image; allocated only when the tree is more than one opaque surface.
    staging: PixelStorage,
    /// `staging` holds the window everywhere outside `fresh`.
    staged: bool,
    /// Armed frame whose hidden-surface frame callbacks already fired without a delivery.
    fired: Option<FrameObject>,
    /// The whole image covered while an exclude rule matches the toplevel.
    exclusion: Layout,
}

/// What one pass over a window session found.
enum Pass {
    Live,
    Gone,
    Failed,
}

impl State {
    /// Start a session on the toplevel `surface` mapped as `generation`; stop it if gone.
    pub(crate) fn start_window_capture(
        &mut self,
        id: u32,
        object: ext::ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
        (surface, generation): (u32, u64),
        content: Content,
    ) {
        let Some(root) = self.toplevel_index(surface, generation) else {
            object.stopped();
            return;
        };

        let toplevel = &self.surfaces[root];
        let bounds = Rect::new(0, 0, toplevel.image_w.max(1), toplevel.image_h.max(1));
        send_constraints(&object, (bounds.w, bounds.h), content);

        let mut session = Session::new(id, Some(object), content);
        session.window = Some(Box::new(Window {
            surface,
            generation,
            bounds,
            layout: 0,
            fresh: FrameDamage::full(bounds),
            staging: PixelStorage::default(),
            staged: false,
            fired: None,
            exclusion: Layout::default(),
        }));

        self.capture.sessions.push(session);
        self.trace
            .push(Event::Capture(CaptureEvent::ToplevelSession {
                id,
                surface,
                generation,
            }));

        self.mark_captured();
    }

    /// Deliver armed window frames with damage. Runs once per loop pass.
    pub(crate) fn flush_window_capture(&mut self) {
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

        let Some(root) = self.toplevel_index(window.surface, window.generation) else {
            return Pass::Gone;
        };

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

        // A copy still running on the worker already counted as this frame's delivery.
        if session.copying.is_some() {
            return Pass::Live;
        }

        let delivered = match self.deliver_window(index, root) {
            Ok(delivered) => delivered,
            Err(()) => return Pass::Failed,
        };

        // A busy target produced no frame; the fence-ready pass delivers and presents.
        if self.capture.sessions[index].fence.is_some() {
            return Pass::Live;
        }

        // Hidden tree surfaces draw at stream rate: once per delivered frame, and
        // once per armed frame that found nothing new, so an idle client is not starved.
        let Some(window) = self.capture.sessions[index].window.as_deref_mut() else {
            return Pass::Live;
        };

        if delivered {
            window.fired = None;
        } else if !window
            .fired
            .as_ref()
            .is_some_and(|fired| same_frame(fired, &armed))
        {
            window.fired = Some(armed);
        } else {
            return Pass::Live;
        }

        self.present_hidden(root);

        Pass::Live
    }

    /// Re-advertise constraints when the toplevel's buffer size changed.
    fn resize_window(&mut self, index: usize, root: usize) {
        let toplevel = &self.surfaces[root];
        let bounds = Rect::new(0, 0, toplevel.image_w, toplevel.image_h);
        let session = &mut self.capture.sessions[index];

        let Some(window) = session.window.as_deref_mut() else {
            return;
        };

        if bounds.w <= 0 || bounds.h <= 0 || bounds == window.bounds {
            return;
        }

        window.bounds = bounds;
        window.fresh = FrameDamage::full(bounds);
        window.staged = false;
        window.staging = PixelStorage::default();

        if let Some(object) = &session.object {
            send_constraints(object, (bounds.w, bounds.h), session.content);
        }

        // Old buffers no longer match; the pending frame fails with buffer_constraints.
        session.slots.clear();
        session.format = None;

        if let Some(frame) = &mut session.frame {
            frame.crop = bounds;
        }
    }

    /// Composite the tree's new damage and deliver the armed frame. `Ok(true)`: frame sent.
    fn deliver_window(&mut self, index: usize, root: usize) -> Result<bool, ()> {
        let members = Members::list(&self.surfaces, root);
        let layout = members.layout(&self.surfaces);
        let session = &mut self.capture.sessions[index];

        let Some(window) = session.window.as_deref_mut() else {
            return Ok(false);
        };

        let bounds = window.bounds;

        if layout != window.layout {
            window.layout = layout;
            window.fresh.add(bounds);
            session.damage(bounds);
        }

        // Covering or uncovering the window changes every pixel of every buffer.
        let mode = self
            .capture
            .exclude
            .mode(&self.surfaces[root], &self.surfaces);
        let window = session.window.as_deref_mut().ok_or(())?;

        if window.exclusion.cover_all(bounds, mode) {
            session.damage(bounds);
        }

        let window = session.window.as_deref_mut().ok_or(())?;
        let toplevel = &self.surfaces[root];
        let span = self.frame_image.map(|image| FrameSpan {
            id: image.id,
            frame: &self.frame,
            width: self.w as usize,
            buffer: image.buffer,
            visible: image.visible,
        });

        let start = stilra_sys::time::monotonic_ns();
        let image = single_image(toplevel, members.as_slice().len(), span);

        if matches!(image, Image::Staging) {
            window.composite(&self.surfaces, &members, span);
        } else {
            window.staged = false;
        }

        let prepare_ns = stilra_sys::time::monotonic_ns() - start;
        let staging = std::mem::take(&mut window.staging);
        let exclusion = std::mem::take(&mut window.exclusion);

        let window_stride = bounds.w as usize * BYTES_PER_PIXEL;

        // The pixels the copy reads, the byte offset of the window origin, the stride.
        let (pixels, offset, stride) = match image {
            Image::Pixels => (&toplevel.pixels, 0, window_stride),
            Image::Frame(offset) => (&self.frame, offset, self.w as usize * BYTES_PER_PIXEL),
            Image::Staging => (&staging, 0, window_stride),
        };

        let frame = &pixels[offset..];

        let source = Source {
            frame,
            stride,
            pool: self.pixel_pool.as_ref(),
            lease: None,
        };

        let overlay = Overlay {
            layout: &exclusion,
            underlay: &[],
            frame,
            stride,
        };

        // The sprite only while the pointer is over the window on screen.
        let shows_cursor = session.content == Content::Output { cursor: true };
        let cursor = shows_cursor
            .then(|| cursor::window_sprite(self.host.position, toplevel))
            .flatten();

        let seq = session.seq;

        let delivery = Delivery {
            source: &source,
            bounds,
            cursor,
            overlay: (!exclusion.covered.is_empty()).then_some(&overlay),
            composed_ns: start,
            prepare_ns,
            trace: &mut self.trace,
            poll: &self.dma_poll,
            lender: Some(Lender {
                jobs: &mut self.capture.jobs,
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

    fn toplevel_index(&self, surface: u32, generation: u64) -> Option<usize> {
        self.surfaces
            .iter()
            .position(|s| s.id == surface && s.map_generation == generation && s.mapped)
    }
}

impl Window {
    /// The window at the origin: frame crop and client damage bounds of its session.
    pub(crate) fn bounds(&self) -> Rect {
        self.bounds
    }

    fn shows(&self, toplevel: &crate::state::Surface) -> bool {
        toplevel.id == self.surface && toplevel.map_generation == self.generation
    }

    /// Bring `staging` up to date over `fresh`; the first pass paints the whole window.
    fn composite(
        &mut self,
        surfaces: &[crate::state::Surface],
        members: &Members,
        span: Option<FrameSpan<'_>>,
    ) {
        let bytes = self.bounds.w as usize * self.bounds.h as usize * BYTES_PER_PIXEL;

        // Sized once per window size; steady-state frames reuse it.
        if self.staging.len() != bytes {
            self.staging = PixelStorage::new(bytes);
            self.staged = false;
        }

        if !self.staged {
            self.fresh = FrameDamage::full(self.bounds);
            self.staged = true;
        }

        let mut canvas = Canvas {
            pixels: &mut self.staging,
            width: self.bounds.w,
        };

        composite::composite(
            &mut canvas,
            self.fresh.rects(),
            surfaces,
            members.as_slice(),
            span,
        );
        self.fresh.clear();
    }
}

/// Whether two frame objects are the same protocol frame.
fn same_frame(first: &FrameObject, second: &FrameObject) -> bool {
    match (first, second) {
        (FrameObject::Ext(first), FrameObject::Ext(second)) => first == second,
        (FrameObject::Wlr(first), FrameObject::Wlr(second)) => first == second,
        _ => false,
    }
}
