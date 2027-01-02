//! Isolated process proving the diff of an unchanged shm commit allocates nothing once warm.

use std::os::unix::fs::FileExt;
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use stilra_sys::memory::{Mapping, anonymous_file};
use wm_buffer::shm::rows::{DiffParams, diff_with_abort};
use wm_core_api::layout::Rect;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_unchanged_diff_does_not_allocate() {
    let (stride, rows) = (1024, 256);
    let file = anonymous_file().unwrap();
    file.set_len((stride * rows) as u64).unwrap();
    let map = Mapping::new(&file, stride * rows).unwrap();
    let rect = Rect::new(0, 0, stride as i32 / 4, rows as i32);
    let params = |previous, previous_arc| DiffParams {
        map: &map,
        source: 0,
        stride,
        rect,
        previous,
        previous_arc,
        epoch: 0,
        allow_abort: true,
    };
    let hashes = diff_with_abort(params(&[], None)).unwrap().hashes;
    let frame = || {
        let diff = diff_with_abort(params(&hashes, Some(&hashes))).unwrap();
        assert!(diff.bands.is_some_and(|bands| bands.is_empty()));
    };

    // The first turn grows the reused buffers.
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);

    // One changed row builds a new row table.
    file.write_all_at(&[42], 0).unwrap();
    count_allocations(true);
    let changed = diff_with_abort(params(&hashes, Some(&hashes))).unwrap();
    count_allocations(false);
    assert!(changed.bands.is_some_and(|bands| !bands.is_empty()));
    assert!(allocation_totals().0 > before.0);
}
