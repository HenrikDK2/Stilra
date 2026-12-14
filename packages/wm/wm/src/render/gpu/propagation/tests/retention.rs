use super::equivalence::resize;
use super::*;

#[test]
#[ignore = "isolated post-burst optimized timing; run with --ignored --nocapture --test-threads=1"]
fn saturated_work_after_a_distinct_burst() {
    with_scene(8, |state| {
        resize(state, 4096);
        for (index, surface) in state.surfaces.iter_mut().enumerate().skip(1) {
            surface.effects.blur = (1_u16 << index) - 1;
        }
        let (mut burst, mut burst_caches) = warm(state);
        let (mut fresh, mut fresh_caches) = warm(state);
        commit(&mut burst, state, Rect::new(2048, 2048, 1, 1));
        burst.apply(state, &mut burst_caches);
        let capacity = (burst.changes.capacity(), burst.full_tiles.capacity());

        // A quiet effects-off frame drops queued work; reusable storage stays.
        state.render.effects_enabled = false;
        state.dirty.clear();
        burst.apply(state, &mut burst_caches);
        assert_eq!(
            capacity,
            (burst.changes.capacity(), burst.full_tiles.capacity())
        );
        state.render.effects_enabled = true;

        let bounds = state.bounds();
        for sample in 0..8 {
            for order in 0..2 {
                let (propagation, caches, label) = if (sample + order) % 2 == 0 {
                    (&mut fresh, &mut fresh_caches, "fresh")
                } else {
                    (&mut burst, &mut burst_caches, "after-distinct")
                };
                let iterations = 8192;
                let (cpu, wall) = measure(state, propagation, caches, bounds, iterations);
                println!(
                    "{{\"retention\":\"{label}\",\"sample\":{sample},\"iterations\":{iterations},\"cpu_ns\":{cpu},\"wall_ns\":{wall},\"queue_capacity\":{},\"full_tile_capacity\":{}}}",
                    propagation.changes.capacity(),
                    propagation.full_tiles.capacity()
                );
            }
        }
    });
}
