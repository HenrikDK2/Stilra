//! The CPU side of the Vulkan import paths allocates nothing for copy regions.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use stilra_sys_vulkan_import::external::bench_api;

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
fn import_hot_paths_allocate_nothing() {
    let regions = count_allocs(|| {
        for _ in 0..64 {
            assert_eq!(bench_api::copy_regions_nv12(), 2);
        }
    });
    assert_eq!(regions, 0, "dma-buf copy regions");
}
