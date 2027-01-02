use super::*;
use wm_commit_dmabuf::renderer_damage::PropagationCommit;

#[derive(Clone, Copy, Debug)]
pub(super) enum Case {
    Quiet,
    Full,
    DuplicateFull,
    Partial,
    ManyPartial,
    LateFull,
    CachedFull,
    Disabled,
    Opacity,
}

pub(super) fn with_sparse(count: usize, case: Case, run: impl FnOnce(&mut State)) {
    with_scene(count - 1, |state| {
        resize(state, 128);
        for source in &mut state.surfaces {
            source.material.effects.blur = 0;
            source.material.effects.opacity = 100;
            source.image.alpha = true;
            source.order.layer = 0;
        }
        // All three are at the front of the first paint stage: the source walk
        // hits the opaque barrier before scanning the unrelated surface tail.
        for source in &mut state.surfaces[..3] {
            source.order.layer = -2;
        }
        let filtered = &mut state.surfaces[1];
        filtered.rect = Some(Rect::new(0, 0, 64, 128));
        filtered.image.w = 64;
        filtered.material.effects.blur = 1;
        state.surfaces[2].image.alpha = false;
        if matches!(case, Case::CachedFull) {
            state.surfaces[3].material.effects.blur = 1;
            state.surfaces[3].order.layer = -2;
        }
        state.render.effects_enabled = !matches!(case, Case::Disabled);
        if matches!(case, Case::Disabled | Case::Opacity) {
            state.surfaces[1].material.effects.blur = 0;
        }
        if matches!(case, Case::Opacity) {
            state.surfaces[1].material.effects.opacity = 75;
        }
        assert_eq!(
            crate::render::visibility::occluder(state, &state.surfaces[2], state.bounds(), true),
            Some(state.bounds())
        );
        run(state);
    });
}

pub(super) fn seed(propagation: &mut Propagation, state: &mut State, case: Case, count: usize) {
    if matches!(case, Case::Quiet) {
        return;
    }
    let repeats = match case {
        Case::ManyPartial | Case::LateFull => count,
        Case::DuplicateFull => 2,
        Case::CachedFull => count - 2,
        _ => 1,
    };
    let patch = match case {
        Case::Partial | Case::ManyPartial => Rect::new(24, 40, 1, 1),
        Case::LateFull => Rect::new(100, 40, 1, 1),
        _ => state.bounds(),
    };
    for _ in 0..repeats {
        commit(propagation, state, patch);
    }
    if matches!(case, Case::LateFull) {
        commit(propagation, state, state.bounds());
        let filtered = &mut state.surfaces[1];
        filtered.damage.add(Rect::new(1, 1, 1, 1));
        propagation.commit(filtered);
        filtered.damage.clear();
    }
    if matches!(case, Case::CachedFull) {
        let bounds = state.bounds();
        let barrier = &mut state.surfaces[2];
        barrier.damage.add(bounds);
        propagation.commit(barrier);
        barrier.damage.clear();
    }
}

pub(super) fn with_bulk(count: usize, run: impl FnOnce(&mut State)) {
    with_scene(count, |state| {
        resize(state, 128);
        for source in &mut state.surfaces[..count] {
            source.material.effects.blur = 0;
            source.image.alpha = true;
        }
        state.surfaces[count].material.effects.blur = 1;
        run(state);
    });
}
