//! Cursor-session requests and their owned sprite capture sessions.
use super::*;
use std::sync::atomic::Ordering;
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_cursor_session_v1::{
    self as cursor_session, ExtImageCopyCaptureCursorSessionV1,
};

fn cursor_session_active(state: &State, id: Option<u32>) -> bool {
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
        let verdict = state.admit_for(client, wm_capture_ops::policy::Grant::Cursor);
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

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::capture::share::ShareActions as _;
    use crate::{
        capture::{CursorSession, Source},
        state::State,
    };
    use std::{os::unix::net::UnixStream, sync::Arc};
    use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_cursor_session_v1::ExtImageCopyCaptureCursorSessionV1;

    #[stilra_unit::test]
    fn stop_all_captures_stops_cursor_sessions() {
        let (harness, _peer) = crate::testing::PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        let mut handle = display.handle();
        let (server, _client_peer) = UnixStream::pair().unwrap();
        let origin = wm_capture_ops::policy::Origin::new(&server, &state.consent.policy);
        let client = handle.insert_client(server, Arc::new(origin)).unwrap();
        let object = client
            .create_resource::<ExtImageCopyCaptureCursorSessionV1, _, State>(
                &handle,
                1,
                super::CursorData::default(),
            )
            .unwrap();
        state
            .capture
            .cursors
            .push(CursorSession::new(1, object, Source::Output(1)));
        assert_eq!(state.capture.cursors.len(), 1);
        assert!(super::cursor_session_active(&state, Some(1)));

        state.stop_all_captures();
        assert!(state.capture.cursors.is_empty());
        assert!(!super::cursor_session_active(&state, Some(1)));
    }
}
