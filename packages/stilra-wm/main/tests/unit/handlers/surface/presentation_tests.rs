use std::{os::unix::net::UnixStream, sync::Arc};
use wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::WpPresentationFeedback;
use wm_state::State;
use wm_surface_proto::Data;
use wm_surface_proto::presentation::{MAX_PENDING_FEEDBACK, push_pending_feedback};

#[stilra_unit::test]
fn pending_feedback_is_capped_and_overflow_is_discarded() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    let idx = scene.surface(0, 1);
    let mut handle = scene.display.handle();
    let (server, _peer) = UnixStream::pair().unwrap();
    let origin = wm_capture_ops::policy::Origin::new(&server, &scene.state.consent.policy);
    let client = handle.insert_client(server, Arc::new(origin)).unwrap();

    for _ in 0..MAX_PENDING_FEEDBACK {
        let fb = client
            .create_resource::<WpPresentationFeedback, _, State>(&handle, 1, Data(()))
            .unwrap();
        assert!(push_pending_feedback(&mut scene.state.surfaces[idx], fb));
    }
    let extra = client
        .create_resource::<WpPresentationFeedback, _, State>(&handle, 1, Data(()))
        .unwrap();
    assert!(!push_pending_feedback(
        &mut scene.state.surfaces[idx],
        extra
    ));
    assert_eq!(
        scene.state.surfaces[idx].frames.presentation.pending.len(),
        MAX_PENDING_FEEDBACK
    );
}
