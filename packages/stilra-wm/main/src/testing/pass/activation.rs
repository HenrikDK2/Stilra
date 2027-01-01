use super::PassHarness;
use crate::handlers::shell::foreign_toplevel::requests::ForeignRequestState as _;
use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::render::corner_key::CornerOutlineState as _;
use crate::testing::Client;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::indicator::IndicatorArrangeState as _;
use wm_core::layout::Rect;

impl PassHarness {
    pub(crate) fn focus_pair() -> (Self, Client) {
        let (mut harness, socket) = PassHarness::new(false);
        let mut client = Client::connect(socket).unwrap();
        client.dispatch().unwrap();
        harness.dispatch_and_flush();
        client.dispatch().unwrap();
        client.create_window("left", 0x123456);
        client.create_window("right", 0x654321);
        client.dispatch().unwrap();
        harness.dispatch_and_flush();
        harness.map_toplevels(2);
        (harness, client)
    }
}

#[stilra_unit::test]
fn activating_visible_tiles_damages_marks_but_raising_floats_repaints_content() {
    let (harness, _client) = PassHarness::focus_pair();
    let [first, second] = [harness.surface_id(0), harness.surface_id(1)];
    let (_display, mut state) = harness.into_parts();
    state.model.focus(second);
    state.arrange();
    state.dirty.clear();

    state.focus_by_pointer();
    state.activate_toplevel(first);
    assert_eq!(state.model.current(), Some(first));
    assert!(!state.dirty.is_empty());
    let tile = state.model.rect(first).unwrap();
    let inside = tile.inset_by(16);
    assert!(state.dirty.iter().all(|rect| rect.clip(inside).is_empty()));

    state.model.set_fullscreen(first, true);
    state.arrange();
    state.dirty.clear();
    state.activate_toplevel(second);
    let shown = state.model.rect(second).unwrap();
    assert!(state.dirty.iter().any(|rect| rect.clip(shown) == shown));
    state.model.set_fullscreen(first, false);

    let overlap = Rect::new(120, 120, 512, 320);
    for id in [first, second] {
        assert!(state.model.set_float(id, true, overlap));
    }
    state.arrange();
    state.dirty.clear();
    state.activate_toplevel(first);
    assert_eq!(state.model.current(), Some(first));
    let raised = state.model.rect(first).unwrap();
    assert!(state.dirty.iter().any(|rect| rect.clip(raised) == raised));
}

#[stilra_unit::test]
fn tiled_hover_marks_preserve_an_unrelated_floating_outline() {
    use crate::state::State;
    let (mut harness, socket) = PassHarness::new(false);
    let mut client = Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    client.dispatch().unwrap();

    for name in ["left", "right", "float"] {
        client.create_window(name, 0x123456);
    }

    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    harness.map_toplevels(3);
    let [a, b, float] = [0, 1, 2].map(|index| harness.surface_id(index));
    let (_display, mut state) = harness.into_parts();
    assert!(
        state
            .model
            .set_float(float, true, Rect::new(12, 12, 120, 100))
    );
    state.model.focus(a);
    state.configure_indicator(wm_core::config::FocusIndicator {
        style: wm_core::config::IndicatorStyle::Outline,
        ..Default::default()
    });
    state.arrange();

    let index = state.surfaces.iter().position(|s| s.id == float).unwrap();
    let surface = &mut state.surfaces[index];
    let content = surface.content();
    surface.content.pixels = None;
    surface.image.w = content.w;
    surface.image.h = content.h;
    surface.image.alpha = true;
    surface.image.pixels = crate::state::PixelStorage::new((content.w * content.h * 4) as usize);
    surface.image.pixels.fill(255);
    surface.image.pixels[..4].fill(0);
    state.update_outline_corners(index, None);

    let outline = |state: &State| {
        let surface = state.surfaces.iter().find(|s| s.id == float).unwrap();
        assert!(surface.decoration.border);
        let tile = surface.rect.unwrap();
        assert!(crate::render::outline::Outline::for_surface(surface, tile).rounded());
        for effects in [false, true] {
            assert!(crate::render::visibility::occluder(state, surface, tile, effects).is_none());
        }

        (
            surface.rect,
            surface.decoration.tiled_outline,
            surface.decoration.indicator.marked,
        )
    };
    let (rect, tiled, marked) = outline(&state);
    assert!(rect.is_some() && !tiled && !marked);

    state.pointer_focus(b);
    assert!(state.arrange_focus_only(Some(a), b));
    let fast = outline(&state);
    assert_eq!(fast, (rect, false, true));
    state.arrange();
    assert_eq!(outline(&state), fast);
}
