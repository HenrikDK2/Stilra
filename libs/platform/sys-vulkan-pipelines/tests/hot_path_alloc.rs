//! Counting recorded work and reading a frame's counters allocate nothing.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{count_allocations, thread_allocations};
use stilra_sys_vulkan_pipelines::sim_counters::{Counter, add, take};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// One test only: counting is switched on and off for the whole process.
#[test]
fn sim_counters_allocate_nothing() {
    // The first use initialises the thread-local fixtures of test builds.
    add(Counter::CopyBytes, 1);
    std::hint::black_box(take());

    let before = thread_allocations();
    count_allocations(true);

    for _ in 0..64 {
        add(Counter::CopyBytes, 4096);
        std::hint::black_box(take());
    }

    count_allocations(false);
    assert_eq!(thread_allocations() - before, 0);
}
