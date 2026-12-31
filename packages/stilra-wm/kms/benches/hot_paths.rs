//! Microbenchmarks of the KMS frame paths: plane planning, the atomic request, GPU target
//! bookkeeping, pacing and the CRTC color tables.
//! Run with `cargo bench -p wm-kms --bench hot_paths -- --counters`.

#[path = "../tests/support/mod.rs"]
mod support;

use stilra_microbench::{Bench, CountingAlloc};
use support::{ColorTables, Pacing, Planning, Request, Targets};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();

    let mut planning = Planning::new();
    bench.run("planes/frame_12", || planning.frame());
    bench.run("planes/candidate", || planning.candidate());

    let mut request = Request::new();
    bench.run("scanout/request_6_planes", || request.build());

    let mut targets = Targets::new();
    bench.run("gpu_target/frame", || targets.frame());

    let mut pacing = Pacing::new();
    bench.run("timing/frame", || pacing.frame());

    let channel = ColorTables::new(false);
    bench.run("sdr_lut/tables_1024", || channel.step());
    let split = ColorTables::new(true);
    bench.run("sdr_lut/split_tables_1024", || split.step());
}
