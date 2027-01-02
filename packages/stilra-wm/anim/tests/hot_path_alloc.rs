//! Isolated process proving the drop zone paint allocates nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_anim::tile_preview::{Colors, paint_zone};
use wm_core_api::layout::Rect;
use wm_state::anim::preview::Zone;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_zone_paint_does_not_allocate() {
    let zone = Zone {
        rect: Rect::new(10, 10, 800, 600),
        alpha: 60,
        radius: 12,
    };
    let colors = Colors {
        fill: [40, 80, 160, 128],
        edge: [200, 200, 255, 255],
    };
    let frame = || {
        let mut pieces = 0;
        paint_zone(zone, colors, Rect::new(0, 0, 1920, 1080), |_, _| {
            pieces += 1;
            Ok::<_, ()>(())
        })
        .unwrap();
        assert!(pieces > 3);
    };

    // The first turn grows the reused buffers.
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
