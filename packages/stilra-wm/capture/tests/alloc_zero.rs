//! Isolated process proving the per-frame damage, placement and time helpers allocate nothing.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_capture::times::Times;
use wm_capture::{content::Content, damage, damage::FrameDamage, placement::Placement};
use wm_core_api::layout::Rect;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn frame_helpers_do_not_allocate() {
    let screen = Rect::new(0, 0, 1920, 1080);
    let placement = Placement {
        source: screen,
        content: Rect::new(0, 0, 1280, 720),
    };
    let mut held = FrameDamage::default();
    let mut times = Times::default();

    let mut frame = || {
        times.aims_for(1);
        times.composed();
        times.note_lease_waits();
        assert!(times.shown(Content::Cursor, 0) > 0);
        assert!(times.pts(false) > 0);

        held.clear();
        // Past the capacity, so the collapse into one box runs too.
        for at in 0..damage::MAX_RECTS as i32 * 2 {
            held.add(Rect::new(at * 20, at * 10, 10, 10));
        }

        let mut merged = FrameDamage::full(screen);
        merged.merge(&held, screen);
        assert!(!held.within(screen).is_empty());

        for &rect in held.rects() {
            assert!(placement.project(rect).is_some());
        }
    };

    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
