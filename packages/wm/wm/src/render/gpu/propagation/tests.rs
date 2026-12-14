use super::*;
use crate::render::gpu::effects::propagation_test_support as cache;
use std::{hint::black_box, time::Instant};
use wayland_server::{Resource, protocol::wl_surface::WlSurface};

mod completion;
mod diagnostics;
mod equivalence;
mod hidden;
mod hidden_cost;
mod hidden_lifecycle;
mod history;
mod outline_diagnostic;
mod pixels;
mod randomized;
mod retention;
mod scaling;
mod transitions;

fn with_scene(filters: usize, run: impl FnOnce(&mut State)) {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let owner = state.surfaces[0].obj.client().unwrap();
    for _ in state.surfaces.len()..filters + 1 {
        let surface = owner
            .create_resource::<WlSurface, _, State>(&display.handle(), 6, ())
            .unwrap();
        state.new_surface(surface);
    }
    let bounds = state.bounds();
    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.mapped = true;
        surface.rect = (index <= filters).then_some(bounds);
        surface.image_w = bounds.w;
        surface.image_h = bounds.h;
        surface.alpha = index != 0;
        surface.border = false;
        surface.stack = if index == 0 { -2 } else { 0 };
        surface.effects.blur = if index == 0 { 0 } else { 12 };
        surface.damage.clear();
    }
    state.render.effects_enabled = filters != 0;
    run(&mut state);
}

fn warm(state: &mut State) -> (Propagation, BlurCaches) {
    let mut propagation = Propagation::default();
    let mut caches = cache::warm(state);
    propagation.apply(state, &mut caches);
    propagation.changes = Vec::new();
    propagation.full_tiles = Vec::new();
    state.dirty.clear();
    cache::clear_stale(&mut caches);
    (propagation, caches)
}

fn commit(propagation: &mut Propagation, state: &mut State, rect: Rect) {
    let bottom = &mut state.surfaces[0];
    bottom.damage.add(rect);
    propagation.commit(bottom);
    bottom.damage.clear();
}

fn measure(
    state: &mut State,
    propagation: &mut Propagation,
    caches: &mut BlurCaches,
    damage: Rect,
    iterations: u32,
) -> (u64, u128) {
    let wall = Instant::now();
    let cpu = stilra_sys::scheduling::thread_cpu_ns();
    for _ in 0..iterations {
        state.dirty.clear();
        cache::clear_stale(caches);
        commit(propagation, state, damage);
        propagation.apply(state, caches);
        black_box(&propagation);
    }
    (
        stilra_sys::scheduling::thread_cpu_ns() - cpu,
        wall.elapsed().as_nanos(),
    )
}

#[test]
fn repeated_full_tile_invalidations_do_not_grow_transitively() {
    with_scene(12, |state| {
        let (mut propagation, mut caches) = warm(state);
        let bounds = state.bounds();
        commit(&mut propagation, state, bounds);
        propagation.apply(state, &mut caches);
        assert_eq!(state.dirty.iter().collect::<Vec<_>>(), [bounds]);
        for (_, stale) in cache::snapshot(&caches) {
            assert_eq!(stale, [bounds]);
        }
        assert!(
            propagation.changes.capacity() <= 32,
            "one rectangle per source should suffice; retained {} entries",
            propagation.changes.capacity()
        );
    });
}

#[test]
#[ignore = "isolated optimized timing; run with --ignored --nocapture --test-threads=1"]
fn propagation_cost_and_retained_capacity() {
    let label =
        std::env::var("STILRA_PROPAGATION_BENCH_LABEL").unwrap_or_else(|_| "production".into());
    for (filters, partial) in [
        (0, false),
        (1, false),
        (2, false),
        (4, false),
        (8, false),
        (12, false),
        (1, true),
        (2, true),
        (8, true),
    ] {
        with_scene(filters, |state| {
            if partial {
                state.w = 4096;
                state.h = 4096;
                state.dirty = wm_core::damage::Damage::new(state.w, state.h);
                let bounds = state.bounds();
                for surface in &mut state.surfaces {
                    surface.rect = surface.rect.map(|_| bounds);
                    surface.image_w = bounds.w;
                    surface.image_h = bounds.h;
                }
                for (index, surface) in state.surfaces.iter_mut().enumerate().skip(1) {
                    surface.effects.blur = (1_u16 << index) - 1;
                }
            }
            let (mut propagation, mut caches) = warm(state);
            let bounds = state.bounds();
            let damage = if partial {
                Rect::new(bounds.w / 2, bounds.h / 2, 1, 1)
            } else {
                bounds
            };
            let iterations = 131_072_u32 >> filters.min(10);
            for sample in 0..6 {
                let (cpu, wall) = measure(state, &mut propagation, &mut caches, damage, iterations);
                println!(
                    "{{\"label\":\"{label}\",\"filters\":{filters},\"partial\":{partial},\"sample\":{sample},\"iterations\":{iterations},\"cpu_ns\":{cpu},\"wall_ns\":{wall},\"queue_capacity\":{},\"full_tile_capacity\":{}}}",
                    propagation.changes.capacity(),
                    propagation.full_tiles.capacity()
                );
            }
        });
    }
}
