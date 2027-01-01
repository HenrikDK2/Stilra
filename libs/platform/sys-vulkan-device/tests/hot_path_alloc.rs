//! The CPU side of the Vulkan hot paths allocates nothing in steady state.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{count_allocations, thread_allocations};
use stilra_sys_vulkan_device::bench_api;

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
    let mut allocations = bench_api::Allocations::new(1024);
    // Let the handle table reach its steady size.
    for _ in 0..4096 {
        allocations.churn();
    }

    let ledger = count_allocs(|| {
        for _ in 0..8192 {
            allocations.churn();
        }
    });
    assert_eq!(ledger, 0, "allocation ledger churn");

    let Some(mut submit) = bench_api::Submit::open() else {
        return eprintln!("skipped: no Vulkan device");
    };

    let submits = count_allocs(|| {
        for _ in 0..64 {
            assert!(submit.step().is_some());
        }
    });
    assert_eq!(submits, 0, "device submit");
}
