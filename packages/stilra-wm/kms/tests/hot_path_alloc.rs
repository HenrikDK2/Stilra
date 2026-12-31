//! Allocation counts of the KMS frame paths.

mod support;

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use support::{Pacing, Planning, Request, Targets};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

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
fn frame_paths_allocate_nothing() {
    let mut planning = Planning::new();
    let mut request = Request::new();
    let mut targets = Targets::new();
    let mut pacing = Pacing::new();
    request.build();
    targets.frame();

    let frames = count_allocs(|| {
        for _ in 0..100 {
            planning.frame();
            request.build();
            targets.frame();
            assert!(pacing.frame().is_some());
        }
    });
    assert_eq!(frames, 0, "plane planning, request, targets and pacing");
}
