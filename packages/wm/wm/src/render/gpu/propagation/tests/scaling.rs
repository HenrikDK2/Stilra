use super::equivalence::{Pair, resize};
use super::*;

fn distinct_scene(filters: usize, run: impl FnOnce(&mut State, Rect)) {
    with_scene(filters, |state| {
        resize(state, 1 << (filters + 3));
        for (index, surface) in state.surfaces.iter_mut().enumerate().skip(1) {
            surface.effects.blur = (1_u16 << index) - 1;
        }
        let center = state.w / 2;
        run(state, Rect::new(center, center, 1, 1));
    });
}

#[test]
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

fn measure_apply(
    state: &mut State,
    caches: &mut BlurCaches,
    iterations: u32,
    mut apply: impl FnMut(&mut State, &mut BlurCaches),
) -> (u64, u128) {
    let wall = Instant::now();
    let cpu = stilra_sys::scheduling::thread_cpu_ns();
    for _ in 0..iterations {
        state.dirty.clear();
        cache::clear_stale(caches);
        apply(state, caches);
    }
    (
        stilra_sys::scheduling::thread_cpu_ns() - cpu,
        wall.elapsed().as_nanos(),
    )
}

fn measure_pair(
    state: &mut State,
    pair: &mut Pair,
    damage: Rect,
    iterations: u32,
    reference: bool,
) -> (u64, u128, usize, usize) {
    let source = state.surfaces[0].id;
    if reference {
        let (cpu, wall) = measure_apply(state, &mut pair.expected, iterations, |state, caches| {
            pair.reference.changes.push((source, damage));
            pair.reference.apply(state, caches);
            black_box(&pair.reference);
        });
        (cpu, wall, pair.reference.changes.capacity(), 0)
    } else {
        let (cpu, wall) = measure_apply(state, &mut pair.actual, iterations, |state, caches| {
            pair.production.changes.push((source, damage));
            pair.production.apply(state, caches);
            black_box(&pair.production);
        });
        (
            cpu,
            wall,
            pair.production.changes.capacity(),
            pair.production.full_tiles.capacity(),
        )
    }
}

#[test]
#[ignore = "isolated larger distinct-path timing; run with --ignored --nocapture --test-threads=1"]
fn distinct_path_scaling_against_traversal_reference() {
    for filters in [8, 10, 12] {
        distinct_scene(filters, |state, damage| {
            let mut pair = Pair::new(state);
            let iterations = 131_072_u32 >> filters;
            for sample in 0..8 {
                for order in 0..2 {
                    let reference = (sample + order) % 2 == 0;
                    let (cpu, wall, queue, keys) =
                        measure_pair(state, &mut pair, damage, iterations, reference);
                    if reference {
                        assert_eq!(pair.reference.entries, 1 << filters);
                    }
                    println!(
                        "{{\"scaling\":true,\"reference\":{reference},\"filters\":{filters},\"sample\":{sample},\"iterations\":{iterations},\"cpu_ns\":{cpu},\"wall_ns\":{wall},\"queue_capacity\":{queue},\"full_tile_capacity\":{keys}}}"
                    );
                }
            }
        });
    }
}

#[test]
#[ignore = "isolated same-binary saturated timing; run with --ignored --nocapture --test-threads=1"]
fn saturated_tiles_against_traversal_reference() {
    for filters in [8, 12] {
        with_scene(filters, |state| {
            let mut pair = Pair::new(state);
            // Both histories are warm. Match production's empty queue storage
            // after priming, so reference capacity excludes that initial burst.
            pair.reference.changes = Vec::new();
            let damage = state.bounds();
            let iterations = 131_072_u32 >> filters.min(10);
            for sample in 0..8 {
                for order in 0..2 {
                    let reference = (sample + order) % 2 == 0;
                    let (cpu, wall, queue, markers) =
                        measure_pair(state, &mut pair, damage, iterations, reference);
                    if reference {
                        assert_eq!(pair.reference.entries, 1 << filters);
                    }
                    println!(
                        "{{\"saturated_reference\":true,\"reference\":{reference},\"filters\":{filters},\"sample\":{sample},\"iterations\":{iterations},\"cpu_ns\":{cpu},\"wall_ns\":{wall},\"queue_capacity\":{queue},\"full_tile_capacity\":{markers}}}"
                    );
                }
            }
        });
    }
}
