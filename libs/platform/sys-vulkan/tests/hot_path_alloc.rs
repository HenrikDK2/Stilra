//! Superseding a commit and listing downscale scissors or post-capture clips
//! allocate nothing.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use stilra_sys_vulkan::vk::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// One test only: `CountingAlloc` counts process-wide.
#[test]
fn frame_hot_paths_allocate_nothing() {
    let mut scratch = Vec::with_capacity(16);
    let (before, _) = allocation_totals();
    count_allocations(true);

    for _ in 0..64 {
        assert_eq!(bench_api::supersede_commits(&mut scratch), 56);
        assert!(bench_api::downscale_scissors() > 0);
        assert!(bench_api::post_capture_clips() > 0);
    }

    count_allocations(false);
    assert_eq!(allocation_totals().0 - before, 0);
}
