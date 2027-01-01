//! The CPU side of the Vulkan import paths allocates nothing per dma-buf copy.
use std::fs::File;
use std::os::fd::AsFd;

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{count_allocations, thread_allocations};
use stilra_sys_vulkan_import::external::bench_api;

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
fn import_hot_paths_allocate_nothing() {
    let regions = count_allocs(|| {
        for _ in 0..64 {
            assert_eq!(bench_api::copy_regions_nv12(), 2);
        }
    });
    assert_eq!(regions, 0, "dma-buf copy regions");

    let path = std::env::temp_dir().join(format!("stilra-nv12-alloc-{}", std::process::id()));
    let frame = File::create_new(&path).expect("create the frame file");
    std::fs::remove_file(&path).expect("unlink the frame file");
    frame
        .set_len(1920 * 1080 * 3 / 2)
        .expect("size the frame file");
    let planes = count_allocs(|| {
        for _ in 0..64 {
            let waits = bench_api::plane_setup_nv12(frame.as_fd()).expect("plane setup");
            assert_eq!(waits, 1);
        }
    });
    assert_eq!(planes, 0, "dma-buf copy planes, stores and waits");
}
