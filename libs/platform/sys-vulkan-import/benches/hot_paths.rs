//! Microbenchmarks for the CPU side of the Vulkan import paths.
//! Run with `cargo bench -p stilra-sys-vulkan-import --bench hot_paths -- --counters`.

use std::fs::File;
use std::os::fd::AsFd;
use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_sys_vulkan_import::external::bench_api;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();
    let frame = frame_file();

    bench.run("import/copy_regions_nv12", || {
        black_box(bench_api::copy_regions_nv12())
    });

    bench.run("import/plane_setup_nv12", || {
        black_box(bench_api::plane_setup_nv12(frame.as_fd()).expect("plane setup"))
    });
}

/// A file as large as a 1080p NV12 frame, standing in for its dma-buf.
fn frame_file() -> File {
    let path = std::env::temp_dir().join(format!("stilra-nv12-bench-{}", std::process::id()));
    let file = File::create_new(&path).expect("create the frame file");
    std::fs::remove_file(&path).expect("unlink the frame file");
    file.set_len(1920 * 1080 * 3 / 2)
        .expect("size the frame file");
    file
}
