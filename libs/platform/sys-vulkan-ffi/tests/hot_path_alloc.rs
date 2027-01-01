//! The CPU side of the Vulkan hot paths allocates nothing in steady state.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{count_allocations, thread_allocations};
use stilra_sys_vulkan_ffi::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(work: impl FnOnce()) -> u64 {
    let before = thread_allocations();
    count_allocations(true);
    work();
    count_allocations(false);
    thread_allocations() - before
}

/// One test only: counting is switched on and off for the whole process.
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
