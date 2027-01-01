use super::super::reference::Reference;
use super::*;
use wm_commit_dmabuf::renderer_damage::PropagationCommit;

pub(super) struct Pair {
    pub production: Propagation,
    pub reference: Reference,
    pub actual: BlurCaches,
    pub expected: BlurCaches,
}

impl Pair {
    pub fn new(state: &mut State) -> Self {
        let (production, actual) = warm(state);
        let mut reference = Reference::default();
        let mut expected = cache::warm(state);
        reference.apply(state, &mut expected);
        reference.changes.clear();
        cache::clear_stale(&mut expected);
        state.dirty.clear();
        Self {
            production,
            reference,
            actual,
            expected,
        }
    }

    pub fn commit(&mut self, state: &mut State, index: usize, rect: Rect) {
        let surface = &mut state.surfaces[index];
        surface.damage.add(rect);
        self.production.commit(surface);
        surface.damage.clear();
    }

    pub fn reset(&mut self, state: &mut State) {
        state.dirty.clear();
        cache::clear_stale(&mut self.actual);
        cache::clear_stale(&mut self.expected);
    }

    pub fn compare(&mut self, state: &mut State) {
        self.reference
            .changes
            .extend_from_slice(&self.production.changes);
        let before: Vec<_> = state.dirty.iter().collect();
        self.production.apply(state, &mut self.actual);
        let actual: Vec<_> = state.dirty.iter().collect();
        state.dirty.clear();
        for rect in before {
            state.dirty.add(rect);
        }
        self.reference.apply(state, &mut self.expected);
        assert_eq!(
            actual,
            state.dirty.iter().collect::<Vec<_>>(),
            "dirty rectangles"
        );
        assert_eq!(
            cache::snapshot(&self.actual),
            cache::snapshot(&self.expected),
            "stale cache rectangles"
        );
    }
}

pub(super) fn resize(state: &mut State, side: i32) {
    state.w = side;
    state.h = side;
    state.dirty = wm_core::damage::Damage::new(side, side);
    let bounds = state.bounds();
    for surface in &mut state.surfaces {
        surface.rect = surface.rect.map(|_| bounds);
        surface.image.w = side;
        surface.image.h = side;
    }
}

#[stilra_unit::test]
fn missing_cache_entries_do_not_stop_cumulative_halo_propagation() {
    for missing in 0..3 {
        with_scene(2, |state| {
            resize(state, 128);
            for surface in &mut state.surfaces[1..] {
                surface.material.effects.blur = 1;
            }
            let mut pair = Pair::new(state);
            if missing == 0 {
                pair.actual = BlurCaches::default();
                pair.expected = BlurCaches::default();
            } else {
                let id = state.surfaces[missing].id;
                cache::omit(&mut pair.actual, id);
                cache::omit(&mut pair.expected, id);
            }
            pair.commit(state, 0, Rect::new(40, 40, 1, 1));
            pair.compare(state);
            assert_eq!(
                state.dirty.iter().collect::<Vec<_>>(),
                [Rect::new(32, 32, 17, 17)]
            );
        });
    }
}

#[stilra_unit::test]
fn initial_commit_does_not_replace_backdrop_invalidation() {
    with_scene(4, |state| {
        resize(state, 96);
        let bounds = state.bounds();
        let mut pair = Pair::new(state);
        for index in [4, 2, 0, 0, 2, 4, 0, 0, 0, 0] {
            pair.commit(state, index, bounds);
        }
        pair.compare(state);
        for (_, stale) in cache::snapshot(&pair.actual) {
            assert_eq!(stale, [bounds]);
        }
    });
}

#[stilra_unit::test]
fn sparse_changes_preserve_bounded_damage_and_cache_merge_order() {
    with_scene(4, |state| {
        resize(state, 512);
        for (index, surface) in state.surfaces.iter_mut().enumerate().skip(1) {
            surface.material.effects.blur = index as u16;
        }
        let mut pair = Pair::new(state);
        for index in 0..100 {
            let patch = Rect::new(16 + index % 10 * 48, 16 + index / 10 * 48, 1, 1);
            pair.commit(state, 0, patch);
            if index % 3 == 0 {
                pair.commit(state, 0, patch);
            }
        }
        pair.compare(state);
        assert!(state.dirty.iter().count() <= 64);
        for (_, stale) in cache::snapshot(&pair.actual) {
            assert!(stale.len() <= 16);
        }
    });
}

#[stilra_unit::test]
fn distinct_partial_paths_are_not_coalesced_or_reordered() {
    with_scene(8, |state| {
        resize(state, 4096);
        for (index, surface) in state.surfaces.iter_mut().enumerate().skip(1) {
            surface.material.effects.blur = (1_u16 << index) - 1;
        }
        let mut pair = Pair::new(state);
        pair.commit(state, 0, Rect::new(2048, 2048, 1, 1));
        pair.compare(state);
        assert_eq!(pair.reference.entries, 256);
        assert_eq!(pair.production.changes.capacity(), 256);
        assert_eq!(
            state.dirty.iter().collect::<Vec<_>>(),
            [Rect::new(1029, 1029, 2039, 2039)]
        );
    });
}

#[stilra_unit::test]
fn repeated_partial_paths_keep_conservative_halo_and_reference_order() {
    with_scene(8, |state| {
        resize(state, 256);
        for surface in &mut state.surfaces[1..] {
            surface.material.effects.blur = 1;
        }
        let mut pair = Pair::new(state);
        pair.commit(state, 0, Rect::new(128, 128, 1, 1));
        pair.compare(state);
        assert_eq!(pair.reference.entries, 256);
        assert!(pair.production.changes.capacity() <= 64);
        assert_eq!(
            state.dirty.iter().collect::<Vec<_>>(),
            [Rect::new(96, 96, 65, 65)]
        );
        // Full-tile tracking allocates nothing for purely partial work.
        assert_eq!(pair.production.full_tiles.capacity(), 0);
    });
}
