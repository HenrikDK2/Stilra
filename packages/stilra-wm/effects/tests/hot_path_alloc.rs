//! Isolated process proving the per-frame backdrop geometry diff allocates nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_core_api::{damage::Damage, layout::Rect};
use wm_effects::{Geometry, History};
use wm_settings::config::Effects;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_geometry_updates_do_not_allocate() {
    let mut scene: [Geometry; 16] = std::array::from_fn(|i| Geometry {
        id: i as u32,
        tile: Rect::new(i as i32 * 100, 0, 96, 96),
        buffer: Rect::new(i as i32 * 100, 0, 96, 96),
        border: false,
        opaque: false,
        animation_opacity: 100,
        alpha_modifier: u32::MAX,
        blur_serial: None,
        outline: [0; 5],
        effects: Effects::default(),
    });
    scene[15].effects.blur = 12;
    let mut history = History::default();
    let mut dirty = Damage::new(1920, 1080);
    let mut frame = || {
        // One moving surface, then the same scene again.
        scene[0].tile.y ^= 8;
        for _ in 0..2 {
            history.update(scene.iter().copied(), &mut dirty, |_, _, _| {});
        }
        dirty.clear();
    };

    // Both geometry lists take a turn as the next one.
    frame();

    // The first turn grows the reused buffers.
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
