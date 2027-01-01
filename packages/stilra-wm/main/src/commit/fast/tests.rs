use crate::commit::fast::FastStateOps as _;
use crate::state::access::AccessState as _;
use crate::testing::scene::Scene;
use crate::window_management::arrange::ArrangeState as _;
use wm_core::layout::Rect;

/// Its tile covers the output, not the size it floats at: that must not look out of date,
/// or every commit of a fullscreen player lays out all windows.
#[stilra_unit::test]
fn a_fullscreen_float_has_nothing_to_settle() {
    let mut scene = Scene::new(1);
    let index = scene.surface(0, 4);
    let state = &mut scene.state;
    let surface = &mut state.surfaces[index];
    surface.mapped = true;
    (surface.image.w, surface.image.h) = (400, 300);
    let id = surface.id;
    state.model.insert_with_geometry(id, None, None);
    state
        .model
        .set_float(id, true, Rect::new(100, 100, 400, 300));
    state.arrange();
    assert!(state.tile_settled(&state.surfaces[index]));

    state.model.set_fullscreen(id, true);
    state.arrange();
    assert_eq!(state.surfaces[index].rect, Some(state.bounds()));
    assert!(state.tile_settled(&state.surfaces[index]));

    // A float that belongs elsewhere is still out of date.
    state.model.set_fullscreen(id, false);
    state.arrange();
    state.model.place(id, Rect::new(200, 200, 400, 300));
    assert!(!state.tile_settled(&state.surfaces[index]));
}
