//! `wp_presentation`: queues feedback on its surface (`render/presentation.rs`).
use crate::handlers::*;
use crate::state::Surface;
use wayland_protocols::wp::presentation_time::server::{wp_presentation, wp_presentation_feedback};
use wp_presentation_feedback::WpPresentationFeedback;

/// Most uncommitted presentation feedback objects queued on one surface.
const MAX_PENDING_FEEDBACK: usize = 64;

pub fn register(d: &DisplayHandle) {
    d.create_global::<State, wp_presentation::WpPresentation, _>(2, ());
}

global!(wp_presentation::WpPresentation, |_s, obj| {
    obj.clock_id(1); // Linux CLOCK_MONOTONIC
});

requests!(wp_presentation_feedback::WpPresentationFeedback);

fn push_pending_feedback(surface: &mut Surface, feedback: WpPresentationFeedback) -> bool {
    if surface.frames.presentation.pending.len() < MAX_PENDING_FEEDBACK {
        surface.frames.presentation.pending.push(feedback);
        true
    } else {
        feedback.discarded();
        false
    }
}

requests!(
    wp_presentation::WpPresentation,
    (),
    |s, _obj, req, _ud, init| {
        if let wp_presentation::Request::Feedback { surface, callback } = req {
            let feedback = init.init(callback, ());
            crate::handlers::pending::mark(s, &surface);

            if let Some(surface) = s.surface_mut(&surface) {
                push_pending_feedback(surface, feedback);
            } else {
                feedback.discarded();
            }
        }
    }
);

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::{os::unix::net::UnixStream, sync::Arc};

    #[stilra_unit::test]
    fn pending_feedback_is_capped_and_overflow_is_discarded() {
        let mut scene = crate::testing::scene::Scene::new(1);
        let idx = scene.surface(0, 1);
        let mut handle = scene.display.handle();
        let (server, _peer) = UnixStream::pair().unwrap();
        let origin = crate::capture::policy::Origin::new(&server, &scene.state.consent.policy);
        let client = handle.insert_client(server, Arc::new(origin)).unwrap();

        for _ in 0..MAX_PENDING_FEEDBACK {
            let fb = client
                .create_resource::<WpPresentationFeedback, _, State>(&handle, 1, ())
                .unwrap();
            assert!(push_pending_feedback(&mut scene.state.surfaces[idx], fb));
        }
        let extra = client
            .create_resource::<WpPresentationFeedback, _, State>(&handle, 1, ())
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
}
