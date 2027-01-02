use wm_state::State;
use wm_capture_model::{Source, cursor_session::CursorSession};
use wm_capture_proto::Data;
use wm_capture_proto::image_copy_capture::{CursorData, MAX_CURSORS_PER_CLIENT, admit_cursor_session};
use wm_capture_ops::share::Bind;
use std::{
    os::unix::net::UnixStream,
    sync::{Arc, atomic::Ordering},
};
use stilra_protocols::server::share::wm_share_v1::WmShareV1;
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_cursor_session_v1::ExtImageCopyCaptureCursorSessionV1;

#[stilra_unit::test]
fn cursor_session_admits_ask_up_to_cap_and_rejects_overflow_or_deny() {
    let (harness, _peer) = stilra_journey::testing::PassHarness::new(false);
    let (display, mut state) = harness.into_parts();
    state.consent.policy.default = wm_core::config::Direct::Ask;
    let mut handle = display.handle();

    let (server, _client_peer) = UnixStream::pair().unwrap();
    let origin = wm_capture_ops::policy::Origin::new(&server, &state.consent.policy);
    let client = handle.insert_client(server, Arc::new(origin)).unwrap();

    let (p_server, _portal_peer) = UnixStream::pair().unwrap();
    let portal = handle
        .insert_client(p_server, Arc::new(wm_window::spawn::PortalPeer))
        .unwrap();
    let bind_data = Arc::new(Bind::default());
    bind_data.ready.store(true, Ordering::Relaxed);
    let bind = portal
        .create_resource::<WmShareV1, _, State>(&handle, 5, Data(Arc::clone(&bind_data)))
        .unwrap();
    state.consent.share.binds.push((bind, bind_data));

    let src = Some(Source::Output(1));
    for _ in 0..MAX_CURSORS_PER_CLIENT {
        assert!(admit_cursor_session(&state, &client, src));
        let id = state.capture.allocate_id();
        let obj = client
            .create_resource::<ExtImageCopyCaptureCursorSessionV1, _, State>(
                &handle,
                1,
                CursorData::default(),
            )
            .unwrap();
        state
            .capture
            .cursors
            .push(CursorSession::new(id, obj, Source::Output(1)));
    }
    assert!(
        !admit_cursor_session(&state, &client, src),
        "cap + 1 must be refused"
    );

    state.capture.cursors.clear();
    state.consent.policy.default = wm_core::config::Direct::Deny;
    assert!(
        !admit_cursor_session(&state, &client, src),
        "Verdict::Deny must be refused"
    );
}
