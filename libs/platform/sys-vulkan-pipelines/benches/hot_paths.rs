//! Microbenchmarks for the counters every recorded Vulkan command feeds.
//! Run with `cargo bench -p stilra-sys-vulkan-pipelines --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_sys_vulkan_pipelines::sim_counters::{Counter, add, take};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();

    bench.run("pipelines/count_and_take", || {
        add(black_box(Counter::CopyBytes), black_box(4096));
        black_box(take())
    });
}
