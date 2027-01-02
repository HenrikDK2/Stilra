//! Allocation counts of the window model calls a pointer drag makes on every motion.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_core_api::keymap::Mods;
use wm_core_api::layout::Rect;
use wm_desktop_model::focus::Desktop;
use wm_settings::config::Config;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const WINDOWS: u32 = 8;

fn count_allocs(mut work: impl FnMut()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();

    after - before
}

/// One test: the counter is process wide, so parallel tests would count each other.
#[test]
fn drag_motion_in_the_window_model_allocates_nothing() {
    let config = Config::parse("", Mods::SUPER).expect("default config");
    let mut model = Desktop::new(config.layouts, 1920, 1080);

    for id in 1..=WINDOWS {
        model.insert_with_geometry(id, None, Some(Rect::new(40, 40, 400, 300)));
    }

    model.focus(1);
    let motions = count_allocs(|| {
        for step in 0..1000 {
            let placed = Rect::new(step % 900, step % 500, 400, 300);
            model.place(1, placed);
            assert!(model.rect(1).is_some());
            model.carry(1, placed, 0);
            assert!(model.placed_tile(1).is_none());
        }
    });
    assert_eq!(motions, 0, "place, rect, carry and placed_tile");
}
