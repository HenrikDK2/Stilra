use wm_anim::peek::AnimationPeekState;
use wm_core::layout::Rect;
use wm_state::State;

#[stilra_unit::test]
fn active_peek_retargets_covers_and_releases_the_old_lift() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    for (id, x) in [(7, 0), (8, 10), (9, 60)] {
        let index = scene.surface(0, id);
        let surface = &mut scene.state.surfaces[index];
        surface.mapped = true;
        surface.x.window = Some(id);
        surface.rect = Some(Rect::new(x, 0, 40, 40));
    }

    let state = &mut scene.state;
    let id = state.surfaces[0].id;
    state.peek_window(Some(id));
    state.advance_peek(u64::MAX);
    assert_eq!(state.surfaces[0].order.lift, 1);
    assert_eq!(state.surfaces[1].visual.unwrap().opacity, 8);

    state.surfaces[1].rect = Some(Rect::new(60, 0, 40, 40));
    state.surfaces[2].rect = Some(Rect::new(10, 0, 40, 40));
    state.peek_validate();
    assert!(state.surfaces[1].visual.is_none());
    assert_eq!(state.surfaces[2].visual.unwrap().opacity, 8);

    state.surfaces[2].rect = None;
    state.peek_validate();
    assert_eq!(state.surfaces[0].order.lift, 0);
    assert!(!state.render.anim.peek.shown());
}

#[stilra_unit::test]
fn peek_lift_and_fade_follow_the_whole_subsurface_tree() {
    use wayland_server::protocol::{wl_subsurface::WlSubsurface, wl_surface::WlSurface};

    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    for (id, x) in [(7, 0), (8, 1), (9, 10), (10, 11)] {
        let index = scene.surface(0, id);
        let surface = &mut scene.state.surfaces[index];
        surface.mapped = true;
        surface.rect = Some(Rect::new(x, 0, 40, 40));
        if index.is_multiple_of(2) {
            surface.x.window = Some(id);
        }
    }

    for (parent, child) in [(0, 1), (2, 3)] {
        let surfaces = &scene.state.surfaces;
        let role = scene.clients[0]
            .0
            .create_resource::<WlSubsurface, wm_lifecycle::Data<WlSurface>, State>(
                &scene.display.handle(),
                6,
                wm_lifecycle::Data(surfaces[child].obj.clone()),
            )
            .unwrap();
        let cached = scene.test_buffer(0);
        let parent = scene.state.surfaces[parent].obj.clone();
        scene.state.surfaces[child].sub = Some(Box::new(
            wm_commit_model::subsurface::Subsurface::caching(role, parent, cached),
        ));
    }

    let state = &mut scene.state;
    state.peek_window(Some(state.surfaces[0].id));
    state.advance_peek(u64::MAX);
    assert_eq!(state.surfaces[0].order.lift, 1);
    assert_eq!(state.surfaces[1].order.lift, 1);
    assert_eq!(state.surfaces[2].visual.unwrap().opacity, 8);
    assert_eq!(state.surfaces[3].visual.unwrap().opacity, 8);
}
