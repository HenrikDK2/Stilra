//! Allocation bounds of the memory dump writers.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{SplitPages, allocation_totals, count_allocations};
use wm_profile_memory::{
    BeforeCopy, ProcessMaps, Window, kib, write_allocator, write_process, write_windows,
};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

/// Half the anonymous mappings the test adds to the report's own.
const REGIONS: usize = 200;

// One test: the counting switch is process-wide.
#[test]
fn memory_writers_stay_within_their_allocation_bounds() {
    let before = BeforeCopy::read();
    let window = Window::since(0);
    let mut out = Vec::with_capacity(4 << 20);
    let allocs = count_allocs(|| {
        before.write(&mut out).unwrap();
        before.write_identity(&mut out).unwrap();
        window.write(&mut out).unwrap();
        write_allocator(&mut out, None).unwrap();
        write_windows(&mut out, &[("gauges", Some(window)), ("kernel", None)]).unwrap();
        std::hint::black_box(kib("Rss: 12 kB\n", "Rss"));
    });
    assert_eq!(allocs, 0, "fixed-size writers");

    let _regions = SplitPages::new(2 * REGIONS).unwrap();
    let maps = ProcessMaps::read();
    out.clear();
    let allocs = count_allocs(|| {
        write_process(&mut out, &maps).unwrap();
    });
    let text = String::from_utf8(out).unwrap();
    let vmas: u64 = text
        .split(r#""vmas":"#)
        .nth(1)
        .and_then(|rest| rest.split(',').next())
        .and_then(|number| number.parse().ok())
        .unwrap();
    // Anonymous mappings cost none; only file-backed paths and classes allocate.
    assert!(vmas > 2 * REGIONS as u64);
    assert!(allocs < vmas, "{allocs} allocations for {vmas} mappings");
}
