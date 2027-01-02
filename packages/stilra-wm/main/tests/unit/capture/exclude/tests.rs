//! Regression tests for C5b: Overview capture redaction and full-screen underlay suppression.

use wm_scene::fill::FillState as _;
pub(crate) mod lifecycle;

use wm_core::damage::Damage;
use wm_core::{
    config::{ExcludeMatch, ExcludeMode, ExcludeRule},
    layout::Rect,
};
use wm_scene::exclude::{ApplyExclusions as _, Exclusions, Scene};
use wm_state::State;

fn rule(app_id: &str, mode: ExcludeMode) -> ExcludeRule {
    ExcludeRule {
        matcher: ExcludeMatch::AppId(app_id.into()),
        mode,
        name: app_id.into(),
    }
}

fn add_toplevel(
    scene: &mut stilra_journey::testing::scene::Scene,
    id: u32,
    app_id: &str,
    workspace: usize,
    rect: Option<Rect>,
    parent_id: Option<u32>,
) -> u32 {
    let idx = scene.surface(0, id);
    let surface_id = {
        let s = &mut scene.state.surfaces[idx];
        s.mapped = true;
        s.window.app_id = Some(app_id.into());
        s.rect = rect;
        s.image.w = rect.map_or(64, |r| r.w);
        s.image.h = rect.map_or(64, |r| r.h);
        s.window.parent_id = parent_id;
        s.id
    };
    scene
        .state
        .model
        .insert_with_geometry(surface_id, None, None);
    if workspace != scene.state.model.active_workspace() {
        scene.state.model.send(workspace);
    }
    surface_id
}

fn update(
    exclude: &mut Exclusions,
    state: &State,
    overview: Option<Rect>,
    dirty: &mut Damage,
) -> bool {
    let scene = Scene {
        surfaces: &state.surfaces,
        model: &state.model,
        banner: None,
        overview,
        has_ghosts: !state.render.anim.ghosts.is_empty(),
        bounds: state.bounds(),
        background: state.desktop_pixel(),
    };
    exclude.update(&scene, dirty)
}

#[stilra_unit::test]
fn overview_suppresses_fullscreen_exclusions_and_blocks_hdr_for_hidden_workspaces() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    scene.state.w = 200;
    scene.state.h = 100;
    scene.state.outputs[0].canvas = Rect::new(0, 0, 200, 100);

    // Active workspace: normal window + overlapped excluded window (covered) + unoverlapped excluded (hidden).
    let secret_hidden = add_toplevel(
        &mut scene,
        1,
        "secret-hidden",
        0,
        Some(Rect::new(0, 0, 50, 50)),
        None,
    );
    let secret_covered = add_toplevel(
        &mut scene,
        2,
        "secret-covered",
        0,
        Some(Rect::new(60, 0, 50, 50)),
        None,
    );
    let _overlap = add_toplevel(
        &mut scene,
        3,
        "public",
        0,
        Some(Rect::new(90, 10, 40, 40)),
        None,
    );
    // Keep overlap above secret_covered in stacking order.
    let _ = (secret_hidden, secret_covered);

    let mut exclude = Exclusions::default();
    exclude.set_rules(vec![
        rule("secret-hidden", ExcludeMode::Mask),
        rule("secret-covered", ExcludeMode::Blur),
    ]);
    let mut dirty = Damage::new(200, 100);

    // Outside overview: active workspace produces both restored and covered layouts.
    assert!(update(&mut exclude, &scene.state, None, &mut dirty));
    assert!(!exclude.layout.restored.is_empty());
    assert!(!exclude.layout.covered.is_empty());
    assert!(!exclude.overview_redacted());
    assert!(exclude.has_overlay());
    assert!(!exclude.is_empty());

    // Enter overview covering the entire output: full-screen underlay/covered are suppressed,
    // has_overlay() is false, while overview_redacted() keeps is_empty() == false (blocking PQ/HDR).
    dirty.clear();
    let overview = Some(Rect::new(0, 0, 200, 100));
    assert!(update(&mut exclude, &scene.state, overview, &mut dirty));
    assert!(exclude.layout.hidden.is_empty());
    assert!(exclude.layout.restored.is_empty());
    assert!(exclude.layout.covered.is_empty());
    assert!(exclude.overview_redacted());
    assert!(!exclude.has_overlay());
    assert!(
        !exclude.is_empty(),
        "HDR/PQ capture must stay blocked during redacted Overview"
    );
    assert!(
        !dirty.is_empty(),
        "entering overview must damage old exclusion rects"
    );

    // Exit overview: full-screen exclusions return.
    dirty.clear();
    assert!(update(&mut exclude, &scene.state, None, &mut dirty));
    assert!(!exclude.layout.restored.is_empty());
    assert!(!exclude.layout.covered.is_empty());
    assert!(!exclude.overview_redacted());
}

#[stilra_unit::test]
fn overview_marks_redacted_when_only_hidden_workspace_has_excluded_window() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    scene.state.w = 200;
    scene.state.h = 100;
    scene.state.outputs[0].canvas = Rect::new(0, 0, 200, 100);

    add_toplevel(
        &mut scene,
        1,
        "public",
        0,
        Some(Rect::new(0, 0, 100, 100)),
        None,
    );
    // Excluded window sits on workspace 1 (not placed on screen: rect = None).
    add_toplevel(&mut scene, 2, "vault", 1, None, None);

    let mut exclude = Exclusions::default();
    exclude.set_rules(vec![rule("vault", ExcludeMode::Mask)]);
    let mut dirty = Damage::new(200, 100);

    update(&mut exclude, &scene.state, None, &mut dirty);
    assert!(
        exclude.is_empty(),
        "hidden workspace window does not affect normal desktop"
    );

    update(
        &mut exclude,
        &scene.state,
        Some(Rect::new(0, 0, 200, 100)),
        &mut dirty,
    );
    assert!(
        exclude.overview_redacted(),
        "overview renders all workspaces so hidden-workspace exclusions must trigger redaction"
    );
    assert!(!exclude.is_empty());
}

#[stilra_unit::test]
fn overview_preserves_exclusions_on_other_outputs() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    scene.state.w = 200;
    scene.state.h = 100;
    scene.state.outputs[0].canvas = Rect::new(0, 0, 100, 100);

    let on_mon0 = add_toplevel(
        &mut scene,
        1,
        "secret",
        0,
        Some(Rect::new(10, 10, 40, 40)),
        None,
    );
    let on_mon1 = add_toplevel(
        &mut scene,
        2,
        "secret",
        0,
        Some(Rect::new(110, 10, 40, 40)),
        None,
    );

    let mut exclude = Exclusions::default();
    exclude.set_rules(vec![rule("secret", ExcludeMode::Mask)]);
    let mut dirty = Damage::new(200, 100);

    // Overview covers only monitor 0 [0..100]; monitor 1 [100..200] keeps full-screen underlay.
    update(
        &mut exclude,
        &scene.state,
        Some(Rect::new(0, 0, 100, 100)),
        &mut dirty,
    );
    assert!(
        !exclude.hides(on_mon0),
        "monitor 0 covered by overview suppresses underlay"
    );
    assert!(
        exclude.hides(on_mon1),
        "monitor 1 outside overview retains underlay"
    );
    assert_eq!(exclude.layout.restored.len(), 1);
    assert_eq!(exclude.layout.restored[0].rect, Rect::new(110, 10, 40, 40));
    assert!(exclude.overview_redacted());
    assert!(exclude.has_overlay());
}

#[stilra_unit::test]
fn overview_scene_filters_excluded_windows_and_children_across_all_workspaces() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    let bounds = Rect::new(0, 0, 200, 100);
    scene.state.w = bounds.w;
    scene.state.h = bounds.h;
    scene.state.outputs[0].canvas = bounds;
    scene.state.model.set_monitor_area(0, bounds);

    // Active workspace (0): public + excluded + transient child of excluded.
    let ws0_public = add_toplevel(
        &mut scene,
        1,
        "public",
        0,
        Some(Rect::new(0, 0, 80, 80)),
        None,
    );
    let ws0_secret = add_toplevel(
        &mut scene,
        2,
        "secret",
        0,
        Some(Rect::new(80, 0, 80, 80)),
        None,
    );
    let ws0_child = add_toplevel(
        &mut scene,
        3,
        "dialog",
        0,
        Some(Rect::new(90, 10, 40, 40)),
        Some(ws0_secret),
    );

    // Hidden workspace (1): public + excluded + transient child of excluded.
    let ws1_public = add_toplevel(&mut scene, 4, "public", 1, None, None);
    let ws1_secret = add_toplevel(&mut scene, 5, "secret", 1, None, None);
    let ws1_child = add_toplevel(&mut scene, 6, "dialog", 1, None, Some(ws1_secret));

    scene
        .state
        .capture
        .exclude
        .set_rules(vec![rule("secret", ExcludeMode::Mask)]);

    let desktop = wm_scene::effects::Scene {
        surfaces: &scene.state.surfaces,
        model: &scene.state.model,
        bounds: scene.state.bounds(),
        background: scene.state.desktop_pixel(),
    };
    let display_scene = wm_window::overview::scene::Scene::from_state(&scene.state, desktop);
    let target = Rect::new(0, 0, 100, 50);

    let drawn = |overview_scene: &wm_window::overview::scene::Scene<'_>, ws: usize| -> Vec<u32> {
        let mut ids = Vec::new();
        overview_scene
            .draw::<()>(ws, target, |surface, _, _| {
                ids.push(surface.id);
                Ok(())
            })
            .unwrap();
        ids
    };

    // Unredacted (local display): sees both public and secret windows on ws 0 and ws 1.
    let local_ws0 = drawn(&display_scene, 0);
    assert!(local_ws0.contains(&ws0_public));
    assert!(local_ws0.contains(&ws0_secret));
    assert!(local_ws0.contains(&ws0_child));

    let local_ws1 = drawn(&display_scene, 1);
    assert!(local_ws1.contains(&ws1_public));
    assert!(local_ws1.contains(&ws1_secret));
    assert!(local_ws1.contains(&ws1_child));

    // Redacted (capture): omits secret windows and their transient children on BOTH workspaces.
    let capture_scene = display_scene.with_exclusions(&scene.state.capture.exclude);
    let cap_ws0 = drawn(&capture_scene, 0);
    assert!(cap_ws0.contains(&ws0_public));
    assert!(!cap_ws0.contains(&ws0_secret));
    assert!(!cap_ws0.contains(&ws0_child));

    let cap_ws1 = drawn(&capture_scene, 1);
    assert!(cap_ws1.contains(&ws1_public));
    assert!(!cap_ws1.contains(&ws1_secret));
    assert!(!cap_ws1.contains(&ws1_child));
}
