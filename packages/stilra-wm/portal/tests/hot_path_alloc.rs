//! Allocation counts of the portal's frame bookkeeping and state-file codecs.

use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use wm_portal::bench_api::{FrameCycle, GrantsFile, ShortcutStore};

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

#[test]
fn frame_bookkeeping_and_state_files_stay_within_their_allocations() {
    let mut cycle = FrameCycle::default();
    let mut store = ShortcutStore::new(256);
    let grants = GrantsFile::new(64);

    assert_eq!(
        count_allocs(|| {
            for _ in 0..1_000 {
                cycle.frame(40);
                cycle.frame(4);
            }
        }),
        0
    );
    assert_eq!(count_allocs(|| store.unchanged()), 0);
    // One buffer for the whole file.
    assert_eq!(
        count_allocs(|| {
            store.encode();
        }),
        1
    );
    // One buffer: default options format without a temporary.
    assert_eq!(
        count_allocs(|| {
            grants.encode();
        }),
        1
    );
    // The app key, output name and grant id of each of the 64 grants.
    assert_eq!(
        count_allocs(|| {
            grants.decode();
        }),
        3 * 64
    );
}
