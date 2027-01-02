use super::equivalence::resize;
use super::*;
use wm_commit_dmabuf::renderer_damage::PropagationCommit;
use wm_view_model::animation_path::Visual;

#[stilra_unit::test]
fn repeated_unplaced_commits_keep_one_nonempty_witness() {
    with_scene(1, |state| {
        let mut propagation = Propagation::default();
        state.surfaces[0].rect = None;
        commit(&mut propagation, state, Rect::new(0, 0, 0, 0));
        propagation.commit(&state.surfaces[0]);
        assert!(propagation.unplaced.is_empty());
        assert_eq!(propagation.unplaced.capacity(), 0);

        for _ in 0..1024 {
            commit(&mut propagation, state, Rect::new(4, 4, 1, 1));
        }
        assert_eq!(propagation.unplaced, [state.surfaces[0].id]);
        assert!(propagation.unplaced.capacity() <= 4);
        assert!(propagation.changes.is_empty());
        assert!(propagation.full_tiles.is_empty());
    });
}

#[stilra_unit::test]
fn unplaced_animated_damage_uses_the_current_drawn_tile() {
    with_scene(1, |state| {
        resize(state, 128);
        let tile = Rect::new(24, 32, 40, 24);
        let source = &mut state.surfaces[0];
        source.visual = Some(Visual {
            base: source.rect.unwrap(),
            tile,
            opacity: 73,
            clip: None,
            stretch: true,
        });
        source.rect = None;
        assert!(source.effect_geometry(GeometryMode::Layout).is_none());
        assert_eq!(
            source.effect_geometry(GeometryMode::Animated).unwrap().tile,
            tile
        );
        state.surfaces[1].material.effects.blur = 1;
        let upper = state.surfaces[1].id;
        let (mut propagation, mut caches) = warm(state);
        commit(&mut propagation, state, Rect::new(3, 4, 1, 1));
        propagation.apply(state, &mut caches);
        let expected = expand(tile, Grid::new(1).halo()).clip(state.bounds());
        assert_eq!(cache::snapshot(&caches), [(upper, vec![expected])]);
        assert!(propagation.unplaced.is_empty());
    });
}

#[stilra_unit::test]
fn unplaced_damage_resolves_after_the_tile_changes() {
    with_scene(1, |state| {
        resize(state, 128);
        let (mut propagation, mut caches) = warm(state);
        state.surfaces[0].rect = None;
        commit(&mut propagation, state, Rect::new(2, 3, 1, 1));
        let tile = Rect::new(80, 48, 32, 24);
        state.surfaces[0].rect = Some(tile);
        propagation.resolve_unplaced(state, GeometryMode::Animated);
        assert_eq!(propagation.changes, [(state.surfaces[0].id, tile)]);
        assert!(propagation.full_tiles.is_empty(), "this is an initial seed");
        assert!(propagation.unplaced.is_empty());
        propagation.apply(state, &mut caches);
        let affected = expand(
            tile,
            Grid::new(state.surfaces[1].material.effects.blur).halo(),
        )
        .clip(state.bounds());
        assert!(
            cache::snapshot(&caches)[0]
                .1
                .iter()
                .any(|r| r.clip(affected) == affected)
        );
    });
}

#[stilra_unit::test]
fn composed_hidden_history_handles_a_later_reveal() {
    for hide_upper in [false, true] {
        with_scene(1, |state| {
            resize(state, 128);
            let bounds = state.bounds();
            let upper = state.surfaces[1].id;
            let (mut propagation, mut caches) = warm(state);
            state.surfaces[0].rect = None;
            if hide_upper {
                state.surfaces[1].rect = None;
                state.render.effects_enabled = false;
            }
            commit(&mut propagation, state, Rect::new(40, 40, 2, 2));
            propagation.apply(state, &mut caches);
            assert!(propagation.unplaced.is_empty());

            // Isolate the next History update. A real disabled composition also
            // evicts these caches in prepare; keeping them here is stricter.
            state.dirty.clear();
            cache::clear_stale(&mut caches);
            for surface in &mut state.surfaces {
                surface.rect = Some(bounds);
            }
            state.render.effects_enabled = true;
            propagation.apply(state, &mut caches);
            assert_eq!(cache::snapshot(&caches), [(upper, vec![bounds])]);
        });
    }
}

#[stilra_unit::test]
fn disabled_apply_clears_unplaced_damage_and_keeps_layout_history() {
    with_scene(1, |state| {
        resize(state, 128);
        let source = &mut state.surfaces[0];
        source.visual = Some(Visual {
            base: source.rect.unwrap(),
            tile: Rect::new(24, 32, 40, 24),
            opacity: 73,
            clip: None,
            stretch: true,
        });
        source.rect = None;
        state.render.effects_enabled = false;
        let (mut propagation, mut caches) = warm(state);
        commit(&mut propagation, state, Rect::new(1, 1, 1, 1));
        propagation.apply(state, &mut caches);
        assert!(propagation.unplaced.is_empty());
        assert!(propagation.changes.is_empty());
        assert_eq!(propagation.changes.capacity(), 0);
        assert!(state.dirty.is_empty());
    });
}

#[stilra_unit::test]
fn opacity_only_apply_consumes_unplaced_damage_without_filtering() {
    with_scene(1, |state| {
        resize(state, 128);
        state.surfaces[1].material.effects.blur = 0;
        state.surfaces[1].material.effects.opacity = 75;
        assert!(state.render.effects_enabled);
        assert!(state.surfaces.iter().all(|s| !filtered(true, s)));
        let (mut propagation, mut caches) = warm(state);
        state.surfaces[0].rect = None;
        commit(&mut propagation, state, Rect::new(1, 1, 1, 1));
        state.surfaces[0].rect = Some(state.bounds());
        propagation.apply(state, &mut caches);
        assert!(propagation.unplaced.is_empty());
        assert!(propagation.changes.is_empty());
        assert!(state.dirty.is_empty());
        assert!(cache::snapshot(&caches).is_empty());
    });
}

#[stilra_unit::test]
fn forgetting_a_pending_removed_source_preserves_upper_invalidation() {
    with_scene(1, |state| {
        resize(state, 128);
        let upper = state.surfaces[1].id;
        let (mut propagation, mut caches) = warm(state);
        state.surfaces[0].rect = None;
        commit(&mut propagation, state, Rect::new(1, 1, 1, 1));
        let removed = state.surfaces.remove(0);
        propagation.forget(removed.id);
        assert!(propagation.unplaced.is_empty());
        propagation.apply(state, &mut caches);
        assert_eq!(cache::snapshot(&caches), [(upper, vec![state.bounds()])]);
    });
}

#[stilra_unit::test]
fn clear_and_forget_allow_a_new_witness_for_the_same_id() {
    for forget in [false, true] {
        with_scene(1, |state| {
            resize(state, 128);
            let bounds = state.bounds();
            let upper = state.surfaces[1].id;
            let (mut propagation, mut caches) = warm(state);
            state.surfaces[0].rect = None;
            commit(&mut propagation, state, Rect::new(1, 1, 1, 1));
            if forget {
                propagation.forget(state.surfaces[0].id);
            } else {
                propagation.clear();
            }
            assert!(propagation.unplaced.is_empty());
            commit(&mut propagation, state, Rect::new(2, 2, 1, 1));
            state.surfaces[0].rect = Some(bounds);
            propagation.apply(state, &mut caches);
            assert_eq!(cache::snapshot(&caches), [(upper, vec![bounds])]);
        });
    }
}

#[stilra_unit::test]
fn forgotten_sources_do_not_accumulate_without_composing() {
    with_scene(63, |state| {
        let mut propagation = Propagation::default();
        for _ in 0..64 {
            for surface in &mut state.surfaces {
                surface.rect = None;
                surface.damage.add(Rect::new(1, 1, 1, 1));
                propagation.commit(surface);
                propagation.forget(surface.id);
                surface.damage.clear();
                assert!(propagation.unplaced.is_empty());
            }
        }
        assert!(propagation.unplaced.capacity() <= 4);
    });
}
