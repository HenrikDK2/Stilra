use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm::testing::internals::output::output_size::display_replaced;
use wm_backend_kms::pacing::*;
use wm_buffer::shm::Buffer;
use wm_gpu_frame::direct::DirectPresent;
use wm_scanout_model::flip_mode::FlipMode;
use wm_state::State;

fn direct_fullscreen_tearing_state(
    with_held: bool,
) -> (
    wayland_server::Display<State>,
    State,
    Box<dyn std::any::Any>,
) {
    let (display, mut state, client_guard) = crate::backend::kms::tests::timing::cursor_state();
    let size = (64, 32);
    display_replaced(&mut state, 1, size, 60_000);
    state.direct.allow_tearing = true;

    let bounds = state.bounds();
    let id = state.surfaces[1].id;
    let client = state.surfaces[1].obj.client().unwrap();

    if with_held {
        let buffer = client
            .create_resource::<WlBuffer, _, State>(
                &display.handle(),
                1,
                Buffer::test_shm(&client, size.0, size.1),
            )
            .unwrap();
        state.surfaces[1].held = DirectPresent::from_resource(&buffer);
    }

    let surface = &mut state.surfaces[1];
    surface.mapped = true;
    surface.rect = Some(bounds);
    surface.image.w = size.0;
    surface.image.h = size.1;
    surface.image.alpha = false;
    surface.decoration.border = false;
    surface.hints.tearing.active = true;
    surface.hints.tearing.current = true;
    state.model.insert_with_geometry(id, None, None);
    state.model.set_fullscreen(id, true);

    (display, state, Box::new(client_guard))
}

#[stilra_unit::test]
fn may_tear_requires_direct_candidate_vsync_mode_and_no_vrr() {
    let (_display, mut state, _client) = direct_fullscreen_tearing_state(true);

    // Direct-scanout candidate on first frame (before prepare_present sets async_flip).
    assert!(may_tear(&state, false, FlipMode::Vsync));
    assert!(may_tear(&state, false, FlipMode::Async));

    // VRR enabled disables tearing even when direct-scanout candidate wants async.
    assert!(!may_tear(&state, true, FlipMode::Vsync));
    assert!(!may_tear(&state, true, FlipMode::Async));

    // Driver AsyncRejected disables tearing even if async_flip was previously set.
    state.direct.async_flip = true;
    assert!(!may_tear(&state, false, FlipMode::AsyncRejected));
    assert!(!may_tear(&state, true, FlipMode::AsyncRejected));
}

#[stilra_unit::test]
fn composed_fullscreen_window_does_not_trigger_may_tear() {
    let (_display, state, _client) = direct_fullscreen_tearing_state(false);
    assert!(!may_tear(&state, false, FlipMode::Vsync));
    assert!(!may_tear(&state, true, FlipMode::Vsync));
    assert!(!may_tear(&state, false, FlipMode::AsyncRejected));
}
