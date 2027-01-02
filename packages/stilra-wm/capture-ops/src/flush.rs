use super::Content;
use super::Session;
use super::copy::Source;
use super::cursor;
use super::handoff::Lender;
use super::underlay;
use crate::jobs::CaptureJobsDone as _;
use crate::{
    CaptureLifecycle as _, CursorSessions as _, DirectWindowCapture as _, HdrCapture as _,
    StreamPacing as _,
};
pub use wm_capture_model::main_copy::{Delivery, deliver};
use wm_render::gpu_capture::CaptureStateOps as _;
use wm_render::views::frame::ViewsFrameState as _;
use wm_scene::fill::FillState as _;

use wm_output::outputs::Output;
use wm_state::State;

use std::os::fd::AsFd;

use wm_core_api::layout::Rect;

pub trait FlushCaptures {
    /// Deliver every captured frame whose buffer has damage.
    ///
    /// Runs once per loop pass, after the frame was handed to the backend.
    fn flush_capture(&mut self);

    /// PQ copies take no sprite or mask: excluded content turns them off per frame,
    /// whatever was offered when the session started. A locked session reads none.
    fn hdr_wanted(&self) -> bool;

    fn flush_active_capture(&mut self);

    /// A busy dma-buf target finished its reads, or worker copies finished:
    /// retry delivery on this loop pass and complete the copied frames.
    fn capture_fence_ready(&mut self);
}

impl FlushCaptures for State {
    #[inline]
    fn flush_capture(&mut self) {
        self.release_unused_hdr_bytes();
        self.capture.times.note_lease_waits();

        if !self.capture.active() {
            return;
        }

        self.flush_active_capture();
    }

    fn hdr_wanted(&self) -> bool {
        self.capture.exclude.is_empty() && self.capture.sessions.iter().any(Session::wants_hdr)
    }

    fn flush_active_capture(&mut self) {
        let bounds = Rect::new(0, 0, self.w, self.h);
        self.refresh_cursor_sprite();
        let locked = self.session.lock.locked();

        let pointer = (!locked)
            .then(|| cursor::sprite_rect(self.pointer.hover.position, bounds, &self.pointer.cursor))
            .flatten();
        let moved_ns = self.capture.pointer.update(pointer.as_ref());
        self.report_cursors(pointer.as_ref());
        self.flush_window_capture();

        let stale = self.stale_areas();
        let composed = stale.is_empty();

        // One monitor shows every share, so all wait for its frame.
        if composed || self.views.several() {
            self.flush_streams(pointer.as_ref(), &stale);
        }

        let hdr_ready = composed && !locked && self.hdr_wanted() && self.fill_hdr_bytes();

        let hdr = Source {
            frame: &self.capture.hdr_bytes,
            stride: self.w as usize * 4,
            pool: None,
            lease: None,
        };

        let output = Source {
            frame: &self.frame,
            stride: self.w as usize * 4,
            pool: self.shm.pool.as_ref(),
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
                Content::Output { .. }
                    if stale.iter().any(|area| !area.clip(bounds).is_empty()) =>
                {
                    continue;
                }
                Content::Output { cursor } => {
                    let cursor = cursor.then_some(pointer.as_ref()).flatten();
                    let cursor = cursor.filter(|placed| placed.within(bounds)).cloned();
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
                shown_ns: self.capture.times.shown(session.content, moved_ns),
                prepare_ns: 0,
                trace: &mut self.trace,
                poll: &self.sync.poll,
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

    fn capture_fence_ready(&mut self) {
        self.capture_jobs_ready();

        for session in &mut self.capture.sessions {
            let ready = session.fence.as_ref().is_some_and(|fence| {
                stilra_sys_dmabuf::dmabuf::sync_file_ready(fence.as_fd()).unwrap_or(true)
            });

            if let (true, Some(fence)) = (ready, session.fence.take())
                && let Err(error) = self.sync.poll.unwatch(fence.as_fd())
            {
                stilra_log::warn!("capture", "cannot unwatch a fence: {error}");
            }
        }

        for stream in &mut self.capture.streams {
            let ready = stream.fence.as_ref().is_some_and(|fence| {
                stilra_sys_dmabuf::dmabuf::sync_file_ready(fence.as_fd()).unwrap_or(true)
            });

            if let (true, Some(fence)) = (ready, stream.fence.take())
                && let Err(error) = self.sync.poll.unwatch(fence.as_fd())
            {
                stilra_log::warn!("capture", "cannot unwatch a fence: {error}");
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
