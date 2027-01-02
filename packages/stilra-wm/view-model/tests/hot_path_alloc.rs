//! Allocation counts of the per-frame compose time record.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_view_model::slow_frames::Frames;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const BUDGET_NS: u64 = 16_666_667;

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
fn recording_frames_allocates_nothing() {
    let mut frames = Frames::default();

    let recorded = count_allocs(|| {
        for frame in 0..1000_u64 {
            drop(frames.time_surface(7));
            let elapsed = BUDGET_NS / 2 + (frame % 2) * BUDGET_NS;
            frames.record(frame * BUDGET_NS, elapsed, BUDGET_NS, None);
            frames.expire(0);
        }
    });

    assert_eq!(recorded, 0, "on-time and slow frames");
    assert!(frames.deadline().is_some(), "slow frames opened a window");
}
