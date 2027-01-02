//! Isolated process proving popup placement allocates nothing.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_core_api::layout::Rect;
use wm_output::scale::Scale;
use wm_shell_model::positioner::Positioner;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn popup_placement_does_not_allocate() {
    let screen = Rect::new(0, 0, 1920, 1080);
    let place = || {
        let popup = Positioner::default().to_physical(Scale::from_120(180));
        assert!(!popup.is_complete());
        std::hint::black_box(popup.rect(std::hint::black_box(screen), screen));
    };

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| place());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
