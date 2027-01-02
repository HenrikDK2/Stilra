//! Unit tests for animated rects and rounded-corner opaque_area handling in capture exclusions.

use wm_core::damage::Damage;
use wm_core::{
    config::{ExcludeMatch, ExcludeMode, ExcludeRule},
    layout::Rect,
};
use wm_scene::exclude::{ApplyExclusions as _, Exclusions, Scene, opaque_area};
use wm_scene::fill::FillState as _;

#[stilra_unit::test]
fn animated_rect_is_redacted_and_animating_surface_is_not_opaque() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    let bounds = Rect::new(0, 0, 200, 100);
    scene.state.w = bounds.w;
    scene.state.h = bounds.h;
    scene.state.outputs[0].canvas = bounds;
    scene.state.model.set_monitor_area(0, bounds);

    let idx = scene.surface(0, 1);
    let secret = {
        let s = &mut scene.state.surfaces[idx];
        s.mapped = true;
        s.window.app_id = Some("secret".into());
        s.rect = Some(Rect::new(0, 0, 80, 80));
        s.image.w = 80;
        s.image.h = 80;
        s.id
    };
    scene.state.model.insert_with_geometry(secret, None, None);

    let moved = Rect::new(40, 10, 80, 80);
    scene.state.surfaces[idx].visual = Some(wm_view_model::animation_path::Visual {
        tile: moved,
        clip: None,
        base: Rect::new(0, 0, 80, 80),
        opacity: 100,
        stretch: false,
    });

    let mut exclude = Exclusions::default();
    exclude.set_rules(vec![ExcludeRule {
        matcher: ExcludeMatch::AppId("secret".into()),
        mode: ExcludeMode::Mask,
        name: "secret".into(),
    }]);
    let mut dirty = Damage::new(200, 100);
    let input = Scene {
        surfaces: &scene.state.surfaces,
        model: &scene.state.model,
        banner: None,
        overview: None,
        has_ghosts: false,
        bounds,
        background: scene.state.desktop_pixel(),
    };
    exclude.update(&input, &mut dirty);
    assert_eq!(exclude.layout.restored.len(), 1);
    assert_eq!(exclude.layout.restored[0].rect, moved);
    assert!(opaque_area(&scene.state.surfaces[idx]).is_none());
}
