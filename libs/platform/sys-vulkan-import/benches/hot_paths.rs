//! Microbenchmarks for the CPU side of the Vulkan import paths.
//! Run with `cargo bench -p stilra-sys-vulkan-import --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_sys_vulkan_import::external::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();

    bench.run("import/copy_regions_nv12", || {
        black_box(bench_api::copy_regions_nv12())
    });
}
