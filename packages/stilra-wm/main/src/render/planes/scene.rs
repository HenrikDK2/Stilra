//! Lives in `wm_compose`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_compose::plane_scene::PlanesSceneState;

#[cfg(feature = "unit-tests")]
use crate::{render::direct::DirectState as _, state::State};
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn bordered_and_animated_surfaces_are_not_plain_for_planes() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let idx = scene.surface(0, 4);
    let bounds = scene.state.bounds();
    scene.state.surfaces[idx].mapped = true;
    scene.state.surfaces[idx].rect = Some(Rect::new(0, 0, 100, 100));
    scene.state.surfaces[idx].image.w = 100;
    scene.state.surfaces[idx].image.h = 100;

    scene.state.surfaces[idx].decoration.border = true;
    assert!(
        !scene
            .state
            .plane_layer(
                &scene.state.surfaces[idx],
                bounds,
                State::color_reaches_output
            )
            .plain
    );

    scene.state.surfaces[idx].decoration.border = false;
    let rect = Rect::new(0, 0, 100, 100);
    scene.state.surfaces[idx].visual = Some(wm_view_model::animation_path::Visual {
        tile: rect,
        clip: None,
        base: rect,
        opacity: 100,
        stretch: false,
    });
    assert!(
        !scene
            .state
            .plane_layer(
                &scene.state.surfaces[idx],
                bounds,
                State::color_reaches_output
            )
            .plain
    );
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn overlay_retirement_repairs_outside_popup_damage_and_uses_actual_cursor_position() {
    use crate::render::planes::{CursorPath, PlaneModel, Planner};

    let mut scene = crate::testing::scene::Scene::new(1);
    let video = scene.surface(0, 4);
    let popup = scene.surface(0, 5);
    let state = &mut scene.state;
    let rect = Rect::new(80, 60, 60, 40);
    {
        let surface = &mut state.surfaces[video];
        surface.mapped = true;
        surface.rect = Some(rect);
        surface.image.w = rect.w;
        surface.image.h = rect.h;
        surface.image.alpha = false;
    }

    state.pointer.hover.position = (100., 80.);
    for (spec, path, overlays) in [
        ("default,cursor=off", CursorPath::Compose, 0),
        ("default", CursorPath::Plane, 1),
    ] {
        let model: PlaneModel = spec.parse().unwrap();
        state.direct.planes = Some(Planner::new(model));
        state.plan_planes(State::color_reaches_output);
        let plan = state.direct.planes.as_ref().unwrap().current().unwrap();
        assert_eq!(plan.cursor, path);
        assert_eq!(plan.overlays.into_iter().flatten().count(), overlays);
    }

    let trigger = Rect::new(90, 75, 4, 4);
    let surface = &mut state.surfaces[popup];
    surface.rect = Some(trigger);
    surface.mapped = true;
    surface.image.w = trigger.w;
    surface.image.h = trigger.h;
    surface.image.alpha = true;
    surface.order.layer = 1;

    state.dirty.clear();
    state.dirty.add(trigger);
    state.plan_planes(State::color_reaches_output);
    let plan = state.direct.planes.as_ref().unwrap().current().unwrap();
    assert!(plan.overlays.into_iter().all(|overlay| overlay.is_none()));
    assert!(state.dirty.iter().any(|damage| damage.clip(rect) == rect));
}
