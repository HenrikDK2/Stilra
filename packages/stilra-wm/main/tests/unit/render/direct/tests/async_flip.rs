use super::*;
use wm::testing::internals::output::output_size::display_replaced;
use wm_commit::hints::ContentKind;
use wm_core::layout::Rect;
use wm_ops_base::session::notice::SessionNoticeState as _;

fn fullscreen_surface(
    with_held: bool,
) -> (
    wayland_server::Display<State>,
    State,
    Box<dyn std::any::Any>,
    u32,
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
    state.model.insert_with_geometry(id, None, None);
    state.model.set_fullscreen(id, true);

    (display, state, Box::new(client_guard), id)
}

#[stilra_unit::test]
fn composed_fullscreen_game_or_tearing_window_does_not_claim_async_flip() {
    let (_display, mut state, _client, _id) = fullscreen_surface(false);
    state.surfaces[1].hints.tearing.active = true;
    state.surfaces[1].hints.tearing.current = true;
    state.surfaces[1]
        .hints
        .content_type
        .apply(ContentKind::Game);

    assert!(
        !state.may_async_flip(),
        "composed fullscreen surface without a held buffer cannot async-flip"
    );

    // Even with a held buffer, an overlay banner forces composition and blocks async flips.
    let (_display, mut state, _client, _id) = fullscreen_surface(true);
    state.surfaces[1].hints.tearing.active = true;
    state.surfaces[1].hints.tearing.current = true;
    state.show_notice("overlay");
    assert!(
        !state.may_async_flip(),
        "overlay blocking direct scanout must also block async-flip pacing bypass"
    );
}

#[stilra_unit::test]
fn direct_scanout_fullscreen_candidate_respects_tearing_and_game_hints() {
    let (_display, mut state, _client, id) = fullscreen_surface(true);
    assert!(
        !state.may_async_flip(),
        "ordinary fullscreen surface without tearing or game hint stays vsync"
    );

    // First frame before prepare_present sets direct.async_flip: game hint allows tearing.
    state.surfaces[1]
        .hints
        .content_type
        .apply(ContentKind::Game);
    assert!(!state.direct.async_flip);
    assert!(
        state.may_async_flip(),
        "direct-scanout fullscreen game candidate may tear on its first frame"
    );

    // Explicit vsync tearing-control hint overrides ContentKind::Game.
    state.surfaces[1].hints.tearing.active = true;
    state.surfaces[1].hints.tearing.current = false;
    assert!(
        !state.may_async_flip(),
        "explicit vsync hint must override ContentKind::Game"
    );

    // Explicit async tearing-control hint enables async flip unless commit timing is ready.
    state.surfaces[1].hints.tearing.current = true;
    assert!(state.may_async_flip());
    state.surfaces[1].frames.timing.ready = true;
    assert!(!state.may_async_flip());
    state.surfaces[1].frames.timing.ready = false;

    // Leaving fullscreen or disabling allow_tearing disables async flip.
    state.model.set_fullscreen(id, false);
    assert!(!state.may_async_flip());
    state.model.set_fullscreen(id, true);
    state.direct.allow_tearing = false;
    assert!(!state.may_async_flip());
    assert_eq!(state.bounds(), Rect::new(0, 0, 64, 32));
}
