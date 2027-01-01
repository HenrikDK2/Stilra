//! Building the copy region of a damaged rectangle allocates nothing.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use stilra_sys_vulkan_memory::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// One test only: `CountingAlloc` counts process-wide.
#[test]
fn upload_hot_paths_allocate_nothing() {
    let (before, _) = allocation_totals();
    count_allocations(true);

    for _ in 0..64 {
        assert!(bench_api::damage_copy_region());
    }

    count_allocations(false);
    assert_eq!(allocation_totals().0 - before, 0);
}
