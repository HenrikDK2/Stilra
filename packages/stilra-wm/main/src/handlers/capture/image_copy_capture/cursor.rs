//! Cursor-session requests and their owned sprite capture sessions.
use super::*;
use std::sync::atomic::Ordering;
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_cursor_session_v1::{
    self as cursor_session, ExtImageCopyCaptureCursorSessionV1,
};

pub(crate) fn cursor_session_active(state: &State, id: Option<u32>) -> bool {
    id.is_some_and(|id| state.capture.cursors.iter().any(|c| c.id == id))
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

        let active = cursor_session_active(state, data.id);
        let verdict = state.admit_for(client, crate::capture::policy::Grant::Cursor);
        let refused = !active || verdict == Verdict::Deny;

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
                permission: Permission::Cursor,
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
