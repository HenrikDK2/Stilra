//! Zero-allocation hot paths of the portal picker: layout, pointer hit testing
//! (cards and the empty-filter state), the card list and a warmed repaint.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use wm_portal_picker_ui::bench_api::PickerBench;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

/// One test per binary: `CountingAlloc` counts the whole process.
#[test]
fn picker_hot_paths_allocate_zero() {
    let mut picker = PickerBench::new();

    // Warm the card order and the glyph and shape caches.
    assert!(picker.layout_and_hit() > 0);
    assert!(picker.empty_hit() > 0);
    assert_eq!(picker.visible_cards(), 24);
    picker.paint_windows();

    let allocs = count_allocs(|| {
        for _ in 0..8 {
            assert!(picker.layout_and_hit() > 0);
            assert!(picker.empty_hit() > 0);
            assert_eq!(picker.visible_cards(), 24);
            picker.paint_windows();
        }
    });
    assert_eq!(allocs, 0, "picker hot paths allocated {allocs} times");
}
