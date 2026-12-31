//! Microbenchmarks for the CPU side of commit, effect and HDR frames.
//! Run with `cargo bench -p stilra-sys-vulkan --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_sys_vulkan::vk::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();
    let mut scratch = Vec::with_capacity(16);

    bench.run("commit/supersede", || {
        black_box(bench_api::supersede_commits(&mut scratch))
    });
    bench.run("effects/downscale_scissors", || {
        black_box(bench_api::downscale_scissors())
    });
    bench.run("hdr/post_capture_clips", || {
        black_box(bench_api::post_capture_clips())
    });
}
