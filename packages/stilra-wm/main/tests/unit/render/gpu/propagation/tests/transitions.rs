use super::equivalence::{Pair, resize};
use super::*;
use wm_scene::underlay::UnderlayState as _;
use wm_view_model::animation_path::Visual;

#[stilra_unit::test]
fn geometry_and_effect_changes_keep_reference_invalidation() {
    for transition in 0..8 {
        with_scene(3, |state| {
            resize(state, 128);
            let mut pair = Pair::new(state);
            pair.commit(state, 0, Rect::new(0, 0, 128, 128));
            match transition {
                0 => state.surfaces[1].rect = None,
                1 => {
                    state.surfaces.remove(0);
                }
                2 => state.surfaces.swap(1, 2),
                3 => {
                    let surface = &mut state.surfaces[1];
                    surface.visual = Some(Visual {
                        base: surface.rect.unwrap(),
                        tile: Rect::new(-8, 12, 144, 96),
                        opacity: 73,
                        clip: None,
                        stretch: true,
                    });
                }
                4 => state.surfaces[1].material.effects.opacity = 67,
                5 => {
                    state.surfaces[1].hints.alpha_modifier.apply(u32::MAX / 2);
                }
                6 => {
                    let surface = &mut state.surfaces[1];
                    let mut region = wm_scene::effects::Region::default();
                    region.add(Rect::new(0, 0, 64, 128));
                    surface
                        .material
                        .blur
                        .apply(&region, wm_output::scale::Scale::ONE);
                    surface.material.blur.set_limited(true);
                }
                _ => {
                    state.surfaces[1].rect = Some(Rect::new(-64, 24, 128, 128));
                    state.surfaces[2].material.force_opaque = true;
                }
            }
            pair.compare(state);
        });
    }
}

fn exclude_shown_surfaces(state: &mut State) {
    use wm_capture::content::Content;
    use wm_capture_model::session::Session;
    use wm_core::config::{ExcludeMatch, ExcludeMode, ExcludeRule};

    for surface in &mut state.surfaces[1..] {
        surface.window.app_id = Some("propagation-excluded".into());
    }
    state.capture.exclude.set_rules(vec![ExcludeRule {
        matcher: ExcludeMatch::AppId("propagation-excluded".into()),
        mode: ExcludeMode::Mask,
        name: "propagation test".into(),
    }]);
    state
        .capture
        .sessions
        .push(Session::new(1, None, Content::Output { cursor: false }));
    state.prepare_capture();
    assert!(state.capture.exclude.hides(state.surfaces[1].id));
}

#[stilra_unit::test]
fn opaque_barriers_and_non_occluding_variants_match_reference() {
    for variant in 0..4 {
        with_scene(4, |state| {
            resize(state, 128);
            let barrier = &mut state.surfaces[1];
            barrier.material.effects.blur = 0;
            barrier.image.alpha = false;
            barrier.rect = Some(Rect::new(0, 0, 64, 128));
            barrier.image.w = 64;
            if variant == 1 {
                barrier.visual = Some(Visual {
                    base: barrier.rect.unwrap(),
                    tile: Rect::new(4, 0, 64, 128),
                    opacity: 100,
                    clip: None,
                    stretch: true,
                });
            } else if variant == 2 {
                barrier.decoration.border = true;
                barrier.decoration.tiled_outline = false;
                barrier.decoration.corners =
                    wm_surface_model::look::Corners::detect(Rect::new(0, 0, 20, 20), 8, |x, y| {
                        if x == 0 && y == 0 { 0 } else { 255 }
                    });
                assert!(wm_render::uses_rounded_outline(barrier));
            } else if variant == 3 {
                exclude_shown_surfaces(state);
            }
            let mut pair = Pair::new(state);
            pair.commit(state, 0, Rect::new(8, 40, 64, 1));
            pair.compare(state);
            assert!(!state.dirty.is_empty());
        });
    }
}

#[stilra_unit::test]
fn empty_changes_and_scratch_resets_do_not_suppress_later_frames() {
    with_scene(8, |state| {
        resize(state, 128);
        let mut pair = Pair::new(state);
        for enabled in [true, false, true, true] {
            state.render.effects_enabled = enabled;
            pair.reset(state);
            pair.commit(state, 0, Rect::new(0, 0, 0, 0));
            pair.commit(state, 0, Rect::new(500, 500, 1, 1));
            pair.compare(state);
            assert!(state.dirty.is_empty());
            pair.reset(state);
            pair.commit(state, 0, Rect::new(40, 40, 1, 1));
            pair.production.clear();
            pair.compare(state);
            pair.reset(state);
            pair.commit(state, 0, Rect::new(40, 40, 1, 1));
            pair.compare(state);
            assert_eq!(state.dirty.is_empty(), !enabled);
        }
    });
}
