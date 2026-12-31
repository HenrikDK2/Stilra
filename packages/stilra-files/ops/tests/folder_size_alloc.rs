//! Allocation-budget hot-path verification for folder_size recursive measurement.

use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, atomic::AtomicBool},
};

use files_ops::folder_size::measure;
use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

static LOCK: Mutex<()> = Mutex::new(());

fn count_allocs(work: impl FnOnce()) -> u64 {
    let _guard = LOCK.lock().unwrap();
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

fn temp_root(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "stilra-fsize-alloc-{label}-{}-{}",
        std::process::id(),
        stilra_sys::time::monotonic_ns()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn flat_directory_measure_scales_with_o1_allocations_independent_of_file_count() {
    let small = temp_root("flat-10");
    let large = temp_root("flat-300");

    for index in 0..10 {
        fs::write(small.join(format!("f{index:03}.bin")), [1u8; 16]).unwrap();
    }

    for index in 0..300 {
        fs::write(large.join(format!("f{index:03}.bin")), [1u8; 16]).unwrap();
    }

    let stop = AtomicBool::new(false);
    let mut small_bytes = None;
    let small_allocs = count_allocs(|| {
        small_bytes = measure(&small, &stop);
    });

    let mut large_bytes = None;
    let large_allocs = count_allocs(|| {
        large_bytes = measure(&large, &stop);
    });

    let _ = fs::remove_dir_all(&small);
    let _ = fs::remove_dir_all(&large);

    assert_eq!(small_bytes, Some(10 * 16));
    assert_eq!(large_bytes, Some(300 * 16));
    assert_eq!(
        small_allocs, large_allocs,
        "per-file stat/getdents loop must do zero heap allocations (10 files: {small_allocs}, 300 files: {large_allocs})"
    );
}
