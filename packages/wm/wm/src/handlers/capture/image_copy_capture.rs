//! `ext_image_copy_capture_manager_v1`: sessions and frames over `capture/`.
//!
//! Behavior: `docs/behavior/behavior-capture.md` `# Screen sharing`. Cursor sessions report the
//! pointer position; their capture sessions deliver the cursor sprite.

use crate::capture::{
    Content, CursorSession, Frame, FrameData, FrameObject, MAX_SESSIONS, OUTPUT_NAME, Session,
    Source, StopReason, fail_frame, policy::Verdict,
};

use crate::handlers::*;

use super::share::{
    consent::{Held, Subject},
    protocol::wm_share_v1::SourceKind,
};

use std::sync::atomic::{AtomicBool, Ordering};
use wayland_protocols::ext::image_copy_capture::v1::server::{
    ext_image_copy_capture_cursor_session_v1::{
        self as cursor_session, ExtImageCopyCaptureCursorSessionV1,
    },
    ext_image_copy_capture_frame_v1::{self as frame, ExtImageCopyCaptureFrameV1},
    ext_image_copy_capture_manager_v1::{self as manager, ExtImageCopyCaptureManagerV1},
    ext_image_copy_capture_session_v1::{self as session, ExtImageCopyCaptureSessionV1},
};

use wm_core::layout::Rect;

/// What an `ext_image_copy_capture_session_v1` captures.
pub(crate) enum SessionData {
    /// Live session (output, toplevel or cursor sprite) with its capture id.
    Capture(u32),
    /// Stopped at creation: sessions beyond the session limit.
    Stopped,
}

/// User data of an `ext_image_copy_capture_cursor_session_v1`.
pub(crate) struct CursorData {
    /// Id in `Capture.cursors`; `None` beyond the session limit, which gets no events.
    id: Option<u32>,
    /// `get_capture_session` was already sent.
    created: AtomicBool,
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ExtImageCopyCaptureManagerV1, _>(1, ());
}

restricted!(ExtImageCopyCaptureManagerV1);

impl Dispatch<ExtImageCopyCaptureManagerV1, ()> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        manager: &ExtImageCopyCaptureManagerV1,
        request: manager::Request,
        _: &(),
        handle: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match request {
            manager::Request::CreateSession {
                session,
                source,
                options,
            } => {
                if !matches!(options, WEnum::Value(_)) {
                    manager.post_error(manager::Error::InvalidOption, "unknown capture option");
                    return;
                }

                if state.capture.live() >= MAX_SESSIONS {
                    init.init(session, SessionData::Stopped).stopped();
                    return;
                }

                let verdict = state.admit(client);

                if verdict == Verdict::Deny {
                    state.refuse_direct();
                    init.init(session, SessionData::Stopped).stopped();
                    return;
                }

                let cursor = options
                    .into_result()
                    .is_ok_and(|options| options.contains(manager::Options::PaintCursors));
                let id = state.capture.allocate_id();
                let object = init.init(session, SessionData::Capture(id));
                let content = Content::Output { cursor };

                match source.data::<Source>() {
                    Some(Source::Toplevel {
                        surface,
                        generation,
                    }) => state.start_window_capture(id, object, (*surface, *generation), content),
                    Some(Source::Output(output_id)) => {
                        if let Some(output) =
                            state.outputs.iter().find(|output| output.id == *output_id)
                        {
                            let selected = Some((output.id, output.canvas));
                            state.start_capture(id, Some(object), content, selected);
                        } else {
                            object.stopped();
                        }
                    }
                    None => object.stopped(),
                }

                // A toplevel gone already stopped the session: nothing to ask about.
                if verdict == Verdict::Ask && state.capture.session_mut(id).is_some() {
                    let title = state.source_title(source.data::<Source>());

                    let output_name =
                        super::image_capture_source::output_name(state, source.data());

                    let subject = match &title {
                        Some(title) => Subject {
                            kind: SourceKind::Toplevel,
                            label: title,
                        },
                        None => Subject {
                            kind: SourceKind::Output,
                            label: output_name.as_deref().unwrap_or(OUTPUT_NAME),
                        },
                    };

                    state.hold(client, handle, Held::Session(id), &subject);
                }
            }
            manager::Request::CreatePointerCursorSession {
                session, source, ..
            } => {
                // A denied client gets a cursor session without events; its
                // capture session stops. `ask` clients get events only while
                // allowed (`State::report_cursors`).
                let source = source.data::<Source>().copied();
                let admitted = source.is_some()
                    && state.capture.live() < MAX_SESSIONS
                    && state.admit(client) != Verdict::Deny;
                let id = admitted.then(|| state.capture.allocate_id());

                let data = CursorData {
                    id,
                    created: AtomicBool::new(false),
                };

                let object = init.init(session, data);

                if let (Some(id), Some(source)) = (id, source) {
                    let cursor = CursorSession::new(id, object, source);
                    state.capture.cursors.push(cursor);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureCursorSessionV1, CursorData> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        cursor: &ExtImageCopyCaptureCursorSessionV1,
        request: cursor_session::Request,
        data: &CursorData,
        handle: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let cursor_session::Request::GetCaptureSession { session } = request else {
            return;
        };

        if data.created.swap(true, Ordering::Relaxed) {
            cursor.post_error(
                cursor_session::Error::DuplicateSession,
                "capture session already created",
            );
            return;
        }

        let verdict = state.admit(client);
        let refused = data.id.is_none() || verdict == Verdict::Deny;

        if refused || state.capture.live() >= MAX_SESSIONS {
            init.init(session, SessionData::Stopped).stopped();
            return;
        }

        let id = state.capture.allocate_id();
        let object = init.init(session, SessionData::Capture(id));
        state.start_capture(id, Some(object), Content::Cursor, None);

        // The sprite waits on the client's consent dialog like any other session.
        if verdict == Verdict::Ask {
            let subject = Subject {
                kind: SourceKind::Output,
                label: OUTPUT_NAME,
            };

            state.hold(client, handle, Held::Session(id), &subject);
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        _: &ExtImageCopyCaptureCursorSessionV1,
        data: &CursorData,
    ) {
        state
            .capture
            .cursors
            .retain(|cursor| Some(cursor.id) != data.id);
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, SessionData> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &ExtImageCopyCaptureSessionV1,
        request: session::Request,
        data: &SessionData,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let session::Request::CreateFrame { frame } = request else {
            return;
        };

        state.refresh_cursor_sprite();
        let sprite = state.capture.sprite_size;

        let bounds = state.bounds();

        let session = match data {
            SessionData::Capture(id) => state.capture.session_mut(*id),
            SessionData::Stopped => None,
        };

        let Some(session) = session else {
            let object = init.init(frame, FrameData::new(0));
            fail_frame(&object, frame::FailureReason::Stopped);
            return;
        };

        if session.frame.as_ref().is_some_and(|f| f.object.is_alive()) {
            object.post_error(session::Error::DuplicateFrame, "frame already exists");
            return;
        }

        // A window session shows its toplevel at the origin, not the output.
        let crop = session.window.as_deref().map_or(
            session
                .content
                .area(session.output.map_or(bounds, |(_, canvas)| canvas), sprite),
            |window| window.bounds(),
        );
        let object = init.init(frame, FrameData::new(session.id));
        session.frame = Some(Frame::new(FrameObject::Ext(object), crop));
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        _: &ExtImageCopyCaptureSessionV1,
        data: &SessionData,
    ) {
        if let SessionData::Capture(id) = data {
            state.end_capture(*id, StopReason::Client);
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, FrameData> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &ExtImageCopyCaptureFrameV1,
        request: frame::Request,
        data: &FrameData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let mut session = state.capture.session_mut(data.session);
        let Some(frame) = session
            .as_deref_mut()
            .and_then(|session| session.frame.as_mut())
            .filter(|frame| frame.object.is_ext(object))
        else {
            // Finished frames, and frames of stopped sessions, are not held by a session.
            if matches!(request, frame::Request::Capture) {
                if data.mark_captured() {
                    object.post_error(frame::Error::AlreadyCaptured, "frame already captured");
                } else {
                    fail_frame(object, frame::FailureReason::Stopped);
                }
            }

            return;
        };

        if frame.captured && !matches!(request, frame::Request::Destroy) {
            object.post_error(frame::Error::AlreadyCaptured, "frame already captured");
            return;
        }

        match request {
            frame::Request::AttachBuffer { buffer } => frame.buffer = Some(buffer),
            frame::Request::DamageBuffer {
                x,
                y,
                width,
                height,
            } => {
                if x < 0 || y < 0 || width <= 0 || height <= 0 {
                    object.post_error(frame::Error::InvalidBufferDamage, "invalid damage");
                    return;
                }

                let crop = frame.crop;
                frame.damage.add(Rect::new(x, y, width, height).clip(crop));
            }
            frame::Request::Capture => {
                if frame.buffer.is_none() {
                    object.post_error(frame::Error::NoBuffer, "no buffer attached");
                    return;
                }

                frame.captured = true;
                data.mark_captured();

                if session.is_some_and(Session::continue_sharing) {
                    state.panel_session_started(data.session);
                }
            }
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &ExtImageCopyCaptureFrameV1,
        data: &FrameData,
    ) {
        let Some(session) = state.capture.session_mut(data.session) else {
            return;
        };

        if session
            .frame
            .as_ref()
            .is_some_and(|f| f.object.is_ext(object))
        {
            session.frame = None;
        }
    }
}
