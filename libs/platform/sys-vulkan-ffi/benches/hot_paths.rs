//! Microbenchmarks for the CPU side of the Vulkan hot paths.
//! Run with `cargo bench -p stilra-sys-vulkan-ffi --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_sys_vulkan_ffi::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();
    let fence = bench_api::Fence::default();

    bench.run(
        "ffi/check_success",
        || black_box(bench_api::check_success()),
    );
    bench.run("ffi/fence_budget", || black_box(fence.step()));
    bench.run("ffi/export_signalled", || {
        black_box(bench_api::export_signalled())
    });
}
