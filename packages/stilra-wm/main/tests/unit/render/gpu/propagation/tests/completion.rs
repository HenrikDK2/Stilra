use super::equivalence::{Pair, resize};
use super::*;
use wm_commit_dmabuf::renderer_damage::PropagationCommit;

pub(crate) mod fixtures;
use fixtures::{Case, seed, with_bulk, with_sparse};

#[stilra_unit::test]
fn full_coverage_stops_before_appending_redundant_work() {
    with_bulk(16, |state| {
        let bounds = state.bounds();
        let mut pair = Pair::new(state);
        for index in 0..16 {
            pair.commit(state, index, bounds);
        }
        assert_eq!(pair.production.changes.capacity(), 16);
        pair.compare(state);
        assert_eq!(pair.reference.entries, 32);
        assert_eq!(
            pair.production.changes.capacity(),
            16,
            "complete coverage must not append the redundant seventeenth event"
        );
    });
}

#[stilra_unit::test]
fn cached_filter_count_can_complete_after_the_scan_budget_shrinks() {
    with_sparse(4, Case::CachedFull, |state| {
        let mut pair = Pair::new(state);
        seed(&mut pair.production, state, Case::CachedFull, 4);
        assert_eq!(pair.production.changes.capacity(), 4);
        pair.compare(state);
        assert_eq!(
            pair.production.changes.capacity(),
            4,
            "the already-known count must prevent the fifth redundant event"
        );
    });
}

#[stilra_unit::test]
fn many_initial_sources_match_the_frozen_traversal() {
    for hidden in [false, true] {
        for missing in [false, true] {
            with_bulk(16, |state| {
                let bounds = state.bounds();
                let upper = state.surfaces[16].id;
                let mut pair = Pair::new(state);
                if missing {
                    pair.actual = BlurCaches::default();
                    pair.expected = BlurCaches::default();
                }
                for index in 0..16 {
                    if hidden {
                        let source = &mut state.surfaces[index];
                        source.rect = None;
                        source.damage.add(Rect::new(1, 1, 1, 1));
                        pair.production.commit(source);
                        source.damage.clear();
                        source.rect = Some(bounds);
                        // Independent expected front-end projection: an unplaced
                        // commit conservatively changes the current full tile.
                        pair.reference.changes.push((source.id, bounds));
                    } else {
                        pair.commit(state, index, bounds);
                    }
                }
                pair.compare(state);
                assert_eq!(pair.reference.entries, 32);
                assert_eq!(state.dirty.iter().collect::<Vec<_>>(), [bounds]);
                if !missing {
                    assert_eq!(cache::snapshot(&pair.actual), [(upper, vec![bounds])]);
                }
                assert!(pair.production.unplaced.is_empty());
            });
        }
    }
}

#[stilra_unit::test]
fn missing_cache_tiles_still_need_cumulative_propagation() {
    for all_missing in [false, true] {
        with_scene(2, |state| {
            resize(state, 128);
            state.surfaces[1].rect = Some(Rect::new(48, 48, 9, 9));
            state.surfaces[1].image.w = 9;
            state.surfaces[1].image.h = 9;
            state.surfaces[1].material.effects.blur = 1;
            state.surfaces[2].material.effects.blur = 1;
            let middle = state.surfaces[1].id;
            let upper = state.surfaces[2].id;
            let mut pair = Pair::new(state);
            cache::omit(&mut pair.actual, middle);
            cache::omit(&mut pair.expected, middle);
            if all_missing {
                pair.actual = BlurCaches::default();
                pair.expected = BlurCaches::default();
            }
            for _ in 0..4 {
                pair.commit(state, 0, Rect::new(52, 52, 1, 1));
            }
            pair.compare(state);
            let affected = Rect::new(44, 44, 17, 17);
            assert_eq!(state.dirty.iter().collect::<Vec<_>>(), [affected]);
            if !all_missing {
                assert_eq!(cache::snapshot(&pair.actual), [(upper, vec![affected])]);
            }
        });
    }
}

#[stilra_unit::test]
fn an_opaque_barrier_does_not_cover_filters_above_it() {
    with_scene(3, |state| {
        resize(state, 128);
        state.surfaces[1].rect = Some(Rect::new(0, 0, 64, 128));
        state.surfaces[1].image.w = 64;
        state.surfaces[1].material.effects.blur = 1;
        state.surfaces[2].material.effects.blur = 0;
        state.surfaces[2].image.alpha = false;
        state.surfaces[3].material.effects.blur = 1;
        let middle = state.surfaces[1].id;
        let upper = state.surfaces[3].id;
        let bounds = state.bounds();
        let mut pair = Pair::new(state);
        cache::omit(&mut pair.actual, middle);
        cache::omit(&mut pair.expected, middle);
        for _ in 0..4 {
            pair.commit(state, 0, bounds);
        }
        pair.commit(state, 2, bounds);
        pair.compare(state);
        assert_eq!(cache::snapshot(&pair.actual), [(upper, vec![bounds])]);
    });
}

#[stilra_unit::test]
fn initial_filtered_commits_are_not_full_backdrop_coverage() {
    with_scene(2, |state| {
        resize(state, 128);
        let bounds = state.bounds();
        let mut pair = Pair::new(state);
        pair.commit(state, 1, bounds);
        pair.commit(state, 0, bounds);
        pair.commit(state, 0, bounds);
        pair.compare(state);
        for (_, stale) in cache::snapshot(&pair.actual) {
            assert_eq!(stale, [bounds]);
        }
    });
}

#[stilra_unit::test]
fn sparse_partial_and_late_full_events_preserve_exact_outputs() {
    for case in [
        Case::Quiet,
        Case::Full,
        Case::DuplicateFull,
        Case::Partial,
        Case::ManyPartial,
        Case::LateFull,
        Case::CachedFull,
        Case::Disabled,
        Case::Opacity,
    ] {
        with_sparse(128, case, |state| {
            let mut pair = Pair::new(state);
            seed(&mut pair.production, state, case, 128);
            pair.compare(state);
            let expected = match case {
                Case::Quiet | Case::Disabled | Case::Opacity => vec![],
                Case::Partial | Case::ManyPartial => vec![Rect::new(20, 36, 9, 9)],
                Case::CachedFull => vec![state.bounds()],
                _ => vec![Rect::new(0, 0, 64, 128)],
            };
            assert_eq!(state.dirty.iter().collect::<Vec<_>>(), expected, "{case:?}");
        });
    }
}
