//! Microbenchmarks for the CPU side of the Vulkan hot paths, on lavapipe.
//! Run with `cargo bench -p stilra-sys-vulkan-device --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_sys_vulkan_device::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();
    let mut allocations = bench_api::Allocations::new(1024);

    bench.run("device/alloc_ledger_churn_1024", || {
        black_box(allocations.churn())
    });

    if let Some(mut submit) = bench_api::Submit::open() {
        bench.run("device/submit", || black_box(submit.step()));
    }
}
