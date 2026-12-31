//! Microbenchmarks for the CPU side of texture uploads.
//! Run with `cargo bench -p stilra-sys-vulkan-memory --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_sys_vulkan_memory::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();

    bench.run("memory/damage_copy_region", || {
        black_box(bench_api::damage_copy_region())
    });
}
