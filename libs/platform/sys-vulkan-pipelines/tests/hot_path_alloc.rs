//! Counting recorded work and reading a frame's counters allocate nothing.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use stilra_sys_vulkan_pipelines::sim_counters::{Counter, add, take};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// One test only: `CountingAlloc` counts process-wide.
#[test]
fn sim_counters_allocate_nothing() {
    // The first use initialises the thread-local fixtures of `test-hooks` builds.
    add(Counter::CopyBytes, 1);
    std::hint::black_box(take());

    let (before, _) = allocation_totals();
    count_allocations(true);

    for _ in 0..64 {
        add(Counter::CopyBytes, 4096);
        std::hint::black_box(take());
    }

    count_allocations(false);
    assert_eq!(allocation_totals().0 - before, 0);
}
