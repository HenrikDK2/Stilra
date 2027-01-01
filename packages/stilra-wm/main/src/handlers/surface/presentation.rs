//! `wp_presentation`: queues feedback on its surface (`render/presentation.rs`).
use crate::handlers::*;
use crate::state::Surface;
use crate::state::access::AccessState as _;
use crate::user_data::Data;
use wayland_protocols::wp::presentation_time::server::{wp_presentation, wp_presentation_feedback};
use wp_presentation_feedback::WpPresentationFeedback;

/// Most uncommitted presentation feedback objects queued on one surface.
const MAX_PENDING_FEEDBACK: usize = 64;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, wp_presentation::WpPresentation, _>(2, Data(()));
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
    Data<()>,
    |s, _obj, req, _ud, init| {
        if let wp_presentation::Request::Feedback { surface, callback } = req {
            let feedback = init.init(callback, Data(()));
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
mod tests;
