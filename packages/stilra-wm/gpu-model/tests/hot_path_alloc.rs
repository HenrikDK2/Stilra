//! Isolated process proving damage coalescing and panel partitioning allocates nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_core_api::{damage::Damage, layout::Rect};
use wm_gpu::coalesce::{PAINT, UPLOAD, coalesce, paint};
use wm_gpu_model::panel::with_scratch;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_damage_does_not_allocate() {
    let rects: [Rect; 24] = std::array::from_fn(|i| Rect::new(i as i32 * 40, 0, 32, 32));
    let mut damage = Damage::new(1920, 1080);
    rects.iter().for_each(|&rect| damage.add(rect));
    damage.add(Rect::new(0, 200, 800, 600));
    let mut out = Vec::new();
    let mut frame = || {
        coalesce(rects, UPLOAD, &mut out);
        coalesce(rects, PAINT, &mut out);
        paint(&damage, &mut out);
        with_scratch(|scratch| {
            scratch.pieces.extend_from_slice(&rects[..4]);
            assert!(!scratch.partition(Rect::new(0, 0, 1920, 1080)).is_empty());
        });
    };

    // The first turn grows the reused buffers.
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
