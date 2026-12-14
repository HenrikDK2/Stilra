//! Independent regressions for the old warm-cache invalidation omissions.
//! The immutable pre-repair binary/logs preserve the separate red diagnostics.
use super::equivalence::{Pair, resize};
use super::*;

fn check_independent_change(change: &str) {
    with_scene(1, |state| {
        resize(state, 96);
        // Both surfaces share a stage, and the source remains translucent when
        // reordered above the filtered surface; it cannot hide stale pixels.
        state.surfaces[0].stack = 0;
        state.surfaces[0].alpha = true;
        let filtered = state.surfaces[1].id;
        let bounds = state.bounds();
        let mut pair = Pair::new(state);
        match change {
            "removal" => {
                state.surfaces.remove(0);
            }
            "reorder" => state.surfaces.swap(0, 1),
            "alpha-modifier" => {
                state.surfaces[0].alpha_modifier.apply(u32::MAX / 2);
                // The commit handler damages this changed presentation state,
                // but there is no buffer damage to pass through commit().
                state.dirty.add(bounds);
            }
            _ => unreachable!(),
        }
        assert!(cache::key_matches(&pair.actual, state, filtered));
        pair.compare(state);
        assert!(!state.dirty.is_empty(), "the output needs repainting");
        let stale = cache::snapshot(&pair.actual)
            .into_iter()
            .find(|(id, _)| *id == filtered)
            .unwrap()
            .1;
        println!(
            "{{\"warm_cache_regression\":\"{change}\",\"key_unchanged\":true,\"traversal_reference_matches\":true,\"stale_rectangles\":{}}}",
            stale.len()
        );
        assert_eq!(stale, [bounds], "{change} must invalidate the backdrop");
    });
}

#[test]
fn removed_lower_source_invalidates_surviving_backdrop() {
    check_independent_change("removal");
}

#[test]
fn reordered_lower_source_invalidates_surviving_backdrop() {
    check_independent_change("reorder");
}

#[test]
fn lower_alpha_modifier_invalidates_surviving_backdrop() {
    check_independent_change("alpha-modifier");
}

#[test]
fn replaced_lower_source_invalidates_old_footprint_at_unchanged_upper_slot() {
    with_scene(2, |state| {
        resize(state, 96);
        for surface in &mut state.surfaces {
            surface.stack = 0;
        }
        state.surfaces[0].rect = Some(Rect::new(0, 0, 40, 96));
        state.surfaces[0].image_w = 40;
        state.surfaces[2].rect = None;
        state.surfaces[2].effects.blur = 0;
        let filtered = state.surfaces[1].id;
        let mut pair = Pair::new(state);

        state.surfaces.remove(0);
        state.surfaces[1].rect = Some(Rect::new(80, 0, 16, 96));
        state.surfaces[1].image_w = 16;
        state.surfaces.swap(0, 1);
        assert_eq!(state.surfaces[1].id, filtered);
        assert!(cache::key_matches(&pair.actual, state, filtered));
        pair.compare(state);
        let old_pixel = Rect::new(8, 40, 1, 1);
        assert!(
            state
                .dirty
                .iter()
                .any(|rect| rect.clip(old_pixel) == old_pixel)
        );
        let stale = cache::snapshot(&pair.actual)
            .into_iter()
            .find(|(id, _)| *id == filtered)
            .unwrap()
            .1;
        assert!(
            stale.iter().any(|rect| rect.clip(old_pixel) == old_pixel),
            "the replacement's disjoint footprint cannot cover the removed source"
        );
    });
}
