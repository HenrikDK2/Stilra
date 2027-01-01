use super::equivalence::resize;
use super::*;
use wm_commit_dmabuf::renderer_damage::PropagationCommit;

fn hidden_roundtrip(state: &mut State, with_damage: bool) -> (Rect, Vec<Rect>) {
    resize(state, 128);
    assert!(
        state
            .surfaces
            .iter()
            .all(|surface| surface.visual.is_none())
    );
    let geometry: Vec<_> = state
        .surfaces
        .iter()
        .map(|surface| surface.effect_geometry(GeometryMode::Animated))
        .collect();
    let tiles: Vec<_> = state.surfaces.iter().map(|surface| surface.rect).collect();
    let upper = state.surfaces[1].id;
    let patch = Rect::new(48, 48, 8, 8);
    let affected = expand(
        patch,
        Grid::new(state.surfaces[1].material.effects.blur).halo(),
    )
    .clip(tiles[1].unwrap());
    let (mut propagation, mut caches) = warm(state);
    assert!(cache::key_matches(&caches, state, upper));
    assert!(
        cache::snapshot(&caches)
            .iter()
            .all(|(_, stale)| stale.is_empty())
    );

    // The workspace roundtrip occurs before another composition. Neither History
    // nor effects::prepare observes the temporarily hidden scene.
    for surface in &mut state.surfaces {
        surface.rect = None;
    }
    state.render.effects_enabled = false;
    let source = &mut state.surfaces[0];
    assert!(source.damage.is_empty());
    if with_damage {
        source.damage.add(patch);
        assert!(!source.damage.is_empty());
    }
    propagation.commit(source);
    // State::apply_commit clears this damage after Renderer::damage returns.
    source.damage.clear();

    for (surface, tile) in state.surfaces.iter_mut().zip(tiles) {
        surface.rect = tile;
    }
    state.render.effects_enabled = true;
    let restored: Vec<_> = state
        .surfaces
        .iter()
        .map(|surface| surface.effect_geometry(GeometryMode::Animated))
        .collect();
    assert!(
        geometry == restored,
        "the scene returned to the same geometry"
    );
    assert!(cache::key_matches(&caches, state, upper));
    state.dirty.add(state.bounds());
    propagation.apply(state, &mut caches);
    let regions = cache::snapshot(&caches)
        .into_iter()
        .find(|(id, _)| *id == upper)
        .unwrap()
        .1;
    (affected, regions)
}

#[stilra_unit::test]
fn nonempty_hidden_commit_before_uncomposed_reveal_stales_backdrop() {
    with_scene(1, |state| {
        let (affected, stale) = hidden_roundtrip(state, true);
        assert!(
            stale.iter().any(|rect| rect.clip(affected) == affected),
            "hidden commit must invalidate {affected:?} after unchanged geometry/key; stale={stale:?}"
        );
    });
}

#[stilra_unit::test]
fn empty_hidden_commit_before_uncomposed_reveal_keeps_backdrop_warm() {
    with_scene(1, |state| {
        let (_, stale) = hidden_roundtrip(state, false);
        assert!(
            stale.is_empty(),
            "empty hidden commit invalidated {stale:?}"
        );
    });
}
