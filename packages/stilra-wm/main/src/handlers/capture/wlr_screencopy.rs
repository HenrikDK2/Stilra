//! `zwlr_screencopy_manager_v1` v3: output and region capture over `capture/`.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`. Each manager owns hidden
//! capture sessions that keep the damage of the client's buffers across
//! frames, so `copy_with_damage` reports damage per buffer. Frames that
//! overlap on one manager use separate sessions. `overlay_cursor` is accepted
//! and ignored until cursor capture lands, like the ext `paint_cursors` option.

use crate::{handlers::desktop::panel::capture::PanelCaptureState as _, user_data::Data};
use wm_capture::frame::{Frame, FrameData, FrameObject};
use wm_capture::target::{Refused, XRGB8888};
use wm_capture_model::session::Formats;
use wm_capture_model::trace::{OUTPUT_NAME, StopReason};
use wm_capture_model::{MAX_SESSIONS, Source};
use wm_capture_ops::consent::{ConsentRequests as _, Held, Permission, Subject};
use wm_capture_ops::lifecycle::CaptureLifecycle as _;
use wm_capture_ops::policy::{CapturePolicy as _, Verdict};

use crate::handlers::*;

use super::share::protocol::wm_share_v1::SourceKind;

use ext::ext_image_copy_capture_frame_v1::FailureReason;
use std::sync::{Mutex, MutexGuard, OnceLock};
use wayland_protocols::ext::image_copy_capture::v1::server as ext;
use wayland_protocols_wlr::screencopy::v1::server::{
    zwlr_screencopy_frame_v1::{
        ZwlrScreencopyFrameV1, {self as frame},
    },
    zwlr_screencopy_manager_v1::{
        ZwlrScreencopyManagerV1, {self as manager},
    },
};

use wm_core::layout::Rect;

/// Highest frame version a request that needs `copy_with_damage` or dma-buf events can use.
const VERSION: u32 = 3;

/// Sessions of one manager object.
#[derive(Default)]
pub(crate) struct Sessions(Mutex<Vec<u32>>);

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ZwlrScreencopyManagerV1, _>(VERSION, Data(()));
}

impl GlobalDispatch<ZwlrScreencopyManagerV1, Data<()>> for State {
    fn can_view(client: Client, _: &Data<()>) -> bool {
        crate::handlers::session::security_context::unrestricted(&client)
    }

    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZwlrScreencopyManagerV1>,
        _: &Data<()>,
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(new, Sessions::default());
    }
}

impl Dispatch<ZwlrScreencopyManagerV1, Sessions> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        _: &ZwlrScreencopyManagerV1,
        request: manager::Request,
        sessions: &Sessions,
        handle: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let (frame, output, region) = match request {
            manager::Request::CaptureOutput { frame, output, .. } => (frame, output, None),
            manager::Request::CaptureOutputRegion {
                frame,
                x,
                y,
                width,
                height,
                output,
                ..
            } => (frame, output, Some(Rect::new(x, y, width, height))),
            _ => return,
        };

        let output_id = crate::output::outputs::output_id(&output);
        let output = state.outputs.iter().find(|output| output.id == output_id);
        let crop = output.map_or_else(Rect::default, |output| {
            region.map_or(output.canvas, |rect| {
                wm_capture_window::source::output_crop(output, rect)
            })
        });
        let selected = output.map(|output| (output.id, output.canvas));
        let session = selected
            .filter(|_| !crop.is_empty())
            .and_then(|selected| state.frame_session(client, handle, sessions, selected));

        let data = FrameData::new(session.unwrap_or(0));
        let object = init.init(frame, Data(data.clone()));
        state.start_frame(session, FrameObject::Wlr(object, data), crop);
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        _: &ZwlrScreencopyManagerV1,
        sessions: &Sessions,
    ) {
        let ids = std::mem::take(&mut *sessions.ids());

        for id in ids {
            let Some(session) = state.capture.session_mut(id) else {
                continue;
            };

            // A pending frame still needs its session; it ends with that frame.
            session.detached = session.frame.is_some();

            if !session.detached {
                state.end_capture(id, StopReason::Client);
            }
        }
    }
}

impl Sessions {
    fn ids(&self) -> MutexGuard<'_, Vec<u32>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

trait Screencopy {
    /// Announce the buffers a new frame accepts and make it the pending frame of `session`.
    fn start_frame(&mut self, session: Option<u32>, frame: FrameObject, crop: Rect);

    /// A session of this manager without a pending frame, else a new one.
    ///
    /// A client the policy refuses gets no session: its frame fails.
    fn frame_session(
        &mut self,
        client: &Client,
        handle: &DisplayHandle,
        sessions: &Sessions,
        output: (u32, Rect),
    ) -> Option<u32>;
}

impl Screencopy for State {
    fn start_frame(&mut self, session: Option<u32>, frame: FrameObject, crop: Rect) {
        let Some(session) = session.and_then(|id| self.capture.session_mut(id)) else {
            frame.fail(FailureReason::Stopped);
            return;
        };

        let FrameObject::Wlr(object, _) = &frame else {
            return;
        };

        let (width, height) = (crop.w as u32, crop.h as u32);
        object.buffer(wl_shm::Format::Xrgb8888, width, height, width * 4);

        // Only version 3 announces several buffer formats, ended by `buffer_done`.
        if session.formats == Formats::SdrAndHdr && object.version() >= VERSION {
            object.buffer(wl_shm::Format::Xrgb2101010, width, height, width * 4);
        }

        if object.version() >= VERSION {
            if dmabuf_supported() {
                object.linux_dmabuf(u32::from_le_bytes(XRGB8888), width, height);
            }

            object.buffer_done();
        }

        session.frame = Some(Frame::new(frame, crop));
    }

    fn frame_session(
        &mut self,
        client: &Client,
        handle: &DisplayHandle,
        sessions: &Sessions,
        output: (u32, Rect),
    ) -> Option<u32> {
        let mut ids = sessions.ids();
        ids.retain(|id| self.capture.session_mut(*id).is_some());

        let idle = ids.iter().copied().find(|id| {
            self.capture
                .session_mut(*id)
                .is_some_and(|session| session.frame.is_none() && session.output == Some(output))
        });

        if idle.is_some() || self.capture.live() >= MAX_SESSIONS {
            return idle;
        }

        let verdict = self.admit(client);

        if verdict == Verdict::Deny {
            self.refuse_direct();
            return None;
        }

        let id = self.capture.allocate_id();
        self.start_capture(
            id,
            None,
            wm_capture::content::Content::Output { cursor: false },
            Some(output),
        );
        ids.push(id);

        if verdict == Verdict::Ask {
            let label = self
                .outputs
                .iter()
                .find(|candidate| candidate.id == output.0)
                .map_or_else(|| OUTPUT_NAME.to_owned(), |output| output.name.clone());
            let subject = Subject {
                permission: Permission::Source(Source::Output(output.0)),
                kind: SourceKind::Output,
                label: &label,
            };

            self.hold(client, handle, Held::Session(id), &subject);
        }

        Some(id)
    }
}

/// Whether frames also accept linux-dmabuf buffers; decided once, not per frame.
fn dmabuf_supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();

    *SUPPORTED.get_or_init(|| wm_gpu::options::device_number().is_ok_and(|device| device != 0))
}

impl Dispatch<ZwlrScreencopyFrameV1, Data<FrameData>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &ZwlrScreencopyFrameV1,
        request: frame::Request,
        data: &Data<FrameData>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let (buffer, wait_for_damage) = match request {
            frame::Request::Copy { buffer } => (buffer, false),
            frame::Request::CopyWithDamage { buffer } => (buffer, true),
            _ => return,
        };

        // A second copy on any frame, delivered or not, is a protocol error.
        if data.mark_captured() {
            object.post_error(frame::Error::AlreadyUsed, "frame already copied");
            return;
        }

        let pending = state
            .capture
            .session_mut(data.session)
            .filter(|session| session.frame_is(object));

        let Some(session) = pending else {
            // Failed at creation, or its session stopped.
            FrameObject::Wlr(object.clone(), (**data).clone()).fail(FailureReason::Stopped);
            return;
        };

        let Some(pending) = session.frame.as_mut() else {
            return;
        };

        // Check the buffer now: a mismatch is a protocol error, not a failed frame.
        let crop = pending.crop;

        // A held session awaits consent and must not map client buffers; a worker copy holds slot indices.
        let checked = if session.held {
            session.check_constraints(&buffer, crop)
        } else if session.copying.is_some() {
            session.check(&buffer, crop)
        } else {
            session.slot(&buffer, crop).map(drop)
        };

        match checked {
            Ok(()) => {}
            Err(Refused::Constraints) => {
                object.post_error(frame::Error::InvalidBuffer, "buffer does not fit the frame");
                return;
            }
            Err(Refused::Unusable) => {
                FrameObject::Wlr(object.clone(), (**data).clone()).fail(FailureReason::Unknown);
                session.frame = None;
                return;
            }
        }

        if let Some(pending) = session.frame.as_mut() {
            pending.buffer = Some(buffer);
            pending.wait_for_damage = wait_for_damage;
            pending.captured = true;

            if session.continue_sharing() {
                state.panel_session_started(data.session);
            }
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &ZwlrScreencopyFrameV1,
        data: &Data<FrameData>,
    ) {
        let Some(session) = state.capture.session_mut(data.session) else {
            return;
        };

        if session.frame_is(object) {
            session.frame = None;
        }

        // The manager is gone: the session ends with its last frame.
        if session.detached && session.frame.is_none() {
            state.end_capture(data.session, StopReason::Client);
        }
    }
}
