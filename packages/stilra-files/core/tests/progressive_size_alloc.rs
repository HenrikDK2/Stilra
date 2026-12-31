//! Zero-allocation hot-path verification for progressive folder sizes and final placement.

use std::sync::Mutex;

use files_core::{Column, Entries, Kind, Sort};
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

#[test]
fn progressive_updates_size_reads_and_final_placement_allocate_zero() {
    let mut entries = Entries::default();
    let a = entries.push("alpha".as_ref(), Kind::Directory).unwrap();
    let b = entries.push("beta".as_ref(), Kind::Directory).unwrap();
    let c = entries.push("gamma".as_ref(), Kind::Directory).unwrap();
    entries.set_directory_size(c, Some(100));
    entries.view(
        Sort {
            column: Column::Size,
            ..Sort::default()
        },
        false,
        "",
    );

    // Prime the tiny progressive side-table once.
    assert!(entries.set_directory_size_progress(a, 10));

    // Subsequent ~100ms progress ticks, size reads, and final placement must do zero heap allocs.
    let allocs = count_allocs(|| {
        for tick in 1..=32u64 {
            assert!(entries.set_directory_size_progress(a, tick * 1024));
            assert_eq!(entries.size(a), Some(tick * 1024));
            assert_eq!(entries.size(c), Some(100));
        }

        let movement = entries.set_directory_size(a, Some(50));
        assert_eq!(movement, Some((1, 0)));
        assert_eq!(entries.size(a), Some(50));
        assert_eq!(entries.size(b), None);
    });

    assert_eq!(
        allocs, 0,
        "progressive size updates and final placement must allocate zero bytes, got {allocs} allocs"
    );
}
