use std::{os::unix::net::UnixStream, sync::Arc};
use wayland_protocols::wp::color_management::v1::server::{
    wp_color_management_output_v1 as output, wp_color_management_surface_feedback_v1 as feedback,
};
use wayland_server::{Resource, protocol::wl_surface::WlSurface};
use wm::testing::internals::user_data::Data;
use wm_state::State;
use wm_surface_proto::Data as ProtocolData;
use wm_view_model::color_protocol::{MAX_FEEDBACK_PER_CLIENT, MAX_OUTPUTS_PER_CLIENT, OutputColor};

#[stilra_unit::test]
fn identity_serial_wraps_without_panic() {
    let mut color = OutputColor {
        serial: u32::MAX,
        ..OutputColor::default()
    };

    assert_ne!(color.next_id(), 0);
}

#[stilra_unit::test]
fn output_and_feedback_caps_reject_excess_and_prune_dead_handles() {
    let (harness, _peer) = wm::testing::PassHarness::new(false);
    let (display, state) = harness.into_parts();
    let mut handle = display.handle();
    let (server, _client_peer) = UnixStream::pair().unwrap();
    let origin = wm_capture_ops::policy::Origin::new(&server, &state.consent.policy);
    let client = handle.insert_client(server, Arc::new(origin)).unwrap();

    let mut color = OutputColor::default();
    for _ in 0..MAX_OUTPUTS_PER_CLIENT {
        let out = client
            .create_resource::<output::WpColorManagementOutputV1, _, State>(
                &handle,
                1,
                ProtocolData(0u32),
            )
            .unwrap();
        assert!(color.track_output(out));
    }
    let extra = client
        .create_resource::<output::WpColorManagementOutputV1, _, State>(
            &handle,
            1,
            ProtocolData(0u32),
        )
        .unwrap();
    assert!(!color.track_output(extra));
    assert_eq!(color.outputs.len(), MAX_OUTPUTS_PER_CLIENT);

    // Destroying an output frees its slot on the next track_output call.
    let dead_id = color.outputs[0].id();
    handle
        .backend_handle()
        .destroy_object::<State>(&dead_id)
        .unwrap();
    let replacement = client
        .create_resource::<output::WpColorManagementOutputV1, _, State>(
            &handle,
            1,
            ProtocolData(0u32),
        )
        .unwrap();
    assert!(color.track_output(replacement));
    assert_eq!(color.outputs.len(), MAX_OUTPUTS_PER_CLIENT);

    let surf = client
        .create_resource::<WlSurface, _, State>(&handle, 1, Data(()))
        .unwrap();
    for _ in 0..MAX_FEEDBACK_PER_CLIENT {
        let fb = client
            .create_resource::<feedback::WpColorManagementSurfaceFeedbackV1, _, State>(
                &handle,
                1,
                ProtocolData(surf.clone()),
            )
            .unwrap();
        assert!(color.track_feedback(fb, surf.clone()));
    }
    let extra_fb = client
        .create_resource::<feedback::WpColorManagementSurfaceFeedbackV1, _, State>(
            &handle,
            1,
            ProtocolData(surf.clone()),
        )
        .unwrap();
    assert!(!color.track_feedback(extra_fb, surf));
    assert_eq!(color.feedback.len(), MAX_FEEDBACK_PER_CLIENT);
}
