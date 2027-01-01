//! The counting allocator sees allocations, bytes and peak live bytes while counting is on.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations, peak_bytes, reset_peak};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn allocations_bytes_and_peak_are_counted_only_while_on() {
    let quiet = allocation_totals();
    let idle: Vec<u8> = Vec::with_capacity(1 << 20);
    assert_eq!(allocation_totals(), quiet, "counting is off by default");
    drop(idle);

    count_allocations(true);
    reset_peak();
    let before = allocation_totals();
    let held: Vec<Vec<u8>> = (0..10).map(|_| Vec::with_capacity(4096)).collect();
    let after = allocation_totals();
    assert!(
        after.0 - before.0 >= 11,
        "ten buffers and the list: {before:?} {after:?}"
    );
    assert!(after.1 - before.1 >= 10 * 4096);
    drop(held);
    // The peak keeps the high-water mark after everything is freed.
    assert!(peak_bytes() >= 10 * 4096);
    reset_peak();
    assert!(peak_bytes() < 4096);
    let block = vec![0u8; 1 << 20];
    assert!(peak_bytes() >= 1 << 20);
    drop(block);
    // Worker threads count too; only the harness's main thread is left out.
    let before = allocation_totals();
    std::thread::spawn(|| drop(std::hint::black_box(Vec::<u8>::with_capacity(1 << 16))))
        .join()
        .expect("worker");
    assert!(allocation_totals().1 - before.1 >= 1 << 16);
    count_allocations(false);
}
