//! Isolated process proving the per-frame capture helpers allocate nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_capture_model::{Capture, exclusions::Exclusions, indicator};
use wm_core_api::layout::Rect;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_helpers_do_not_allocate() {
    let capture = Capture::default();
    let mut exclusions = Exclusions::default();
    let mut ring = Vec::new();
    let screen = Rect::new(0, 0, 1920, 1080);
    let mut frame = || {
        assert!(!capture.has_window_capture());
        assert!(!capture.captures_toplevel(1, 1));
        exclusions.next.clear();
        exclusions.hide(1, Rect::new(100, 100, 400, 300));
        exclusions.hide(2, Rect::new(300, 200, 400, 300));
        assert!(!exclusions.next.restored.is_empty());
        ring.clear();
        indicator::append(&mut ring, screen, screen, [[0; 3]; 2]);
        assert!(!ring.is_empty());
    };

    // Two warm frames: `subtract` swaps its two buffers.
    frame();
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
