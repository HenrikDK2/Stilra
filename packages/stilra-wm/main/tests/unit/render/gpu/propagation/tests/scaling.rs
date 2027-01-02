use super::equivalence::{Pair, resize};
use super::*;

fn distinct_scene(filters: usize, run: impl FnOnce(&mut State, Rect)) {
    with_scene(filters, |state| {
        resize(state, 1 << (filters + 3));
        for (index, surface) in state.surfaces.iter_mut().enumerate().skip(1) {
            surface.material.effects.blur = (1_u16 << index) - 1;
        }
        let center = state.w / 2;
        run(state, Rect::new(center, center, 1, 1));
    });
}

#[stilra_unit::test]
fn larger_distinct_paths_preserve_every_rectangle() {
    distinct_scene(10, |state, damage| {
        let mut pair = Pair::new(state);
        pair.commit(state, 0, damage);
        pair.compare(state);
        assert_eq!(pair.reference.entries, 1024);
        assert_eq!(pair.production.changes.capacity(), 1024);
        assert_eq!(
            state.dirty.iter().collect::<Vec<_>>(),
            [Rect::new(5, 5, 8183, 8183)]
        );
    });
}
