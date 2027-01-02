use wm_capture_ops::share::actions::ShareActions as _;
use wm_capture_proto::image_copy_capture::CursorData;
use wm_capture_proto::image_copy_capture::cursor::cursor_session_active;
use wm_capture_ops::cursor::CursorSession;
use wm_capture_model::Source;
use wm_state::State;
use std::{os::unix::net::UnixStream, sync::Arc};
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_cursor_session_v1::ExtImageCopyCaptureCursorSessionV1;

#[stilra_unit::test]
fn stop_all_captures_stops_cursor_sessions() {
    let (harness, _peer) = stilra_journey::testing::PassHarness::new(false);
    let (display, mut state) = harness.into_parts();
    let mut handle = display.handle();
    let (server, _client_peer) = UnixStream::pair().unwrap();
    let origin = wm_capture_ops::policy::Origin::new(&server, &state.consent.policy);
    let client = handle.insert_client(server, Arc::new(origin)).unwrap();
    let object = client
        .create_resource::<ExtImageCopyCaptureCursorSessionV1, _, State>(
            &handle,
            1,
            CursorData::default(),
        )
        .unwrap();
    state
        .capture
        .cursors
        .push(CursorSession::new(1, object, Source::Output(1)));
    assert_eq!(state.capture.cursors.len(), 1);
    assert!(cursor_session_active(&state, Some(1)));

    state.stop_all_captures();
    assert!(state.capture.cursors.is_empty());
    assert!(!cursor_session_active(&state, Some(1)));
}
