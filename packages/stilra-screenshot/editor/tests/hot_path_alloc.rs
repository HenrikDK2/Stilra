//! Zero-allocation hot-path verification for toolbar layout/hit-testing and
//! warmed partial-damage repaint in `stilra-screenshot-editor`.

use stilra_microbench::CountingAlloc;
use stilra_screenshot_editor::bench_api::{PartialBench, toolbar_layout_and_hit};
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use stilra_ui::Rect;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const FONT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../libs/toolkit/font/tests/fixtures/NotoSans.ttf"
);

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

#[test]
fn toolbar_and_partial_repaint_hot_paths_allocate_zero() {
    let bounds = Rect::new(0, 0, 1920, 1080);
    let toolbar_allocs = count_allocs(|| {
        for x in (400..1400).step_by(20) {
            let _ = toolbar_layout_and_hit(bounds, (x, 1040));
        }
    });
    assert_eq!(
        toolbar_allocs, 0,
        "toolbar layout and hit-testing must allocate zero bytes, got {toolbar_allocs} allocs"
    );

    let mut partial = PartialBench::new(1920, 1080, FONT);
    // Warm up glyphs, shapes, and saved pixel buffer across all crop widths.
    for _ in 0..24 {
        assert!(partial.step());
    }

    let partial_allocs = count_allocs(|| {
        for _ in 0..10 {
            assert!(partial.step());
        }
    });
    assert_eq!(
        partial_allocs, 0,
        "warmed partial-damage repaint must allocate zero bytes, got {partial_allocs} allocs"
    );
}
