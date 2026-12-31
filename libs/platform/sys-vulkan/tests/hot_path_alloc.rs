//! The CPU side of the Vulkan hot paths allocates nothing in steady state.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use stilra_sys_vulkan::vk::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    allocation_totals().0 - before
}

/// One test only: `CountingAlloc` counts process-wide.
#[test]
fn vulkan_hot_paths_allocate_nothing() {
    let fence = bench_api::Fence::default();

    let results = count_allocs(|| {
        for _ in 0..64 {
            assert!(bench_api::check_success());
            assert!(fence.step() > 0);
            assert!(bench_api::export_signalled());
        }
    });
    assert_eq!(results, 0, "result checks and fence exports");
}
