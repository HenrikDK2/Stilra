use super::equivalence::{Pair, resize};
use super::*;

pub(super) fn region(horizontal: bool) -> wm_scene::effects::Region {
    let mut region = wm_scene::effects::Region::default();
    for rect in if horizontal {
        [Rect::new(0, 0, 96, 16), Rect::new(0, 80, 96, 16)]
    } else {
        [Rect::new(0, 0, 16, 96), Rect::new(80, 0, 16, 96)]
    } {
        region.add(rect);
    }
    region
}

#[stilra_unit::test]
fn property_changes_invalidate_upper_cache_without_refiltering_own_backdrop() {
    for change in ["alpha", "region-shape", "enable-region", "disable-region"] {
        with_scene(2, |state| {
            resize(state, 96);
            let source = &mut state.surfaces[1];
            source
                .material
                .blur
                .apply(&region(false), wm_output::scale::Scale::ONE);
            source.material.blur.set_limited(change != "enable-region");
            let own = source.id;
            let upper = state.surfaces[2].id;
            let mut pair = Pair::new(state);
            let bounds = state.bounds();
            let source = &mut state.surfaces[1];
            let serial = source.material.blur.serial;
            match change {
                "alpha" => {
                    source.hints.alpha_modifier.apply(u32::MAX / 2);
                }
                "region-shape" => {
                    let before = source.blur_bounds();
                    source
                        .material
                        .blur
                        .apply(&region(true), wm_output::scale::Scale::ONE);
                    assert_eq!(source.blur_bounds(), before);
                    assert_ne!(source.material.blur.serial, serial);
                }
                "enable-region" => source.material.blur.set_limited(true),
                "disable-region" => source.material.blur.set_limited(false),
                _ => unreachable!(),
            }
            if change != "region-shape" {
                assert_eq!(source.material.blur.serial, serial);
            }
            assert!(cache::key_matches(&pair.actual, state, own));
            assert!(cache::key_matches(&pair.actual, state, upper));
            assert!(
                state
                    .surfaces
                    .iter()
                    .all(|surface| surface.damage.is_empty())
            );
            state.dirty.add(bounds);
            pair.compare(state);
            for (id, stale) in cache::snapshot(&pair.actual) {
                if id == own {
                    assert!(stale.is_empty(), "own backdrop unchanged: {change}");
                } else if id == upper {
                    assert_eq!(stale, [bounds], "upper backdrop changed: {change}");
                }
            }
        });
    }
}

#[stilra_unit::test]
fn inactive_region_edits_do_not_invalidate_backdrops() {
    with_scene(2, |state| {
        resize(state, 96);
        let source = &mut state.surfaces[1];
        source
            .material
            .blur
            .apply(&region(false), wm_output::scale::Scale::ONE);
        let before = source.effect_geometry(GeometryMode::Animated).unwrap();
        assert!(!source.blur_limited());
        let mut pair = Pair::new(state);
        let source = &mut state.surfaces[1];
        source
            .material
            .blur
            .apply(&region(true), wm_output::scale::Scale::ONE);
        assert!(source.effect_geometry(GeometryMode::Animated) == Some(before));
        let bounds = state.bounds();
        state.dirty.add(bounds);
        pair.compare(state);
        assert!(
            cache::snapshot(&pair.actual)
                .iter()
                .all(|(_, stale)| stale.is_empty())
        );
    });
}
