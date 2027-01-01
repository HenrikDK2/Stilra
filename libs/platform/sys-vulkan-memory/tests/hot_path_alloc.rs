//! Building the copy region of a damaged rectangle allocates nothing.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{count_allocations, thread_allocations};
use stilra_sys_vulkan_memory::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// One test only: counting is switched on and off for the whole process.
#[test]
fn upload_hot_paths_allocate_nothing() {
    let before = thread_allocations();
    count_allocations(true);

    for _ in 0..64 {
        assert!(bench_api::damage_copy_region());
    }

    count_allocations(false);
    assert_eq!(thread_allocations() - before, 0);
}
