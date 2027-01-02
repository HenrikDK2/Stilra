//! Allocation counts of the per-frame shm row diff.

use std::sync::Arc;
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use stilra_sys::memory::{Mapping, OutputMemory};
use wm_buffer::shm::rows::{DiffParams, RowDiff, diff_with_abort};
use wm_core_api::layout::Rect;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const SIDE: usize = 256;
const STRIDE: usize = SIDE * 4;

fn count_allocs(mut work: impl FnMut()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();

    after - before
}

/// One test: the counter is process wide, so parallel tests would count each other.
#[test]
fn an_unchanged_frame_allocates_nothing_and_a_changed_one_does() {
    let (mut backing, file) = OutputMemory::new(STRIDE * SIDE).expect("memory");
    let map = Mapping::new(&file, STRIDE * SIDE).expect("mapping");
    let rect = Rect::new(0, 0, SIDE as i32, SIDE as i32);
    let diff = |previous: Option<&Arc<Vec<u64>>>| -> RowDiff {
        diff_with_abort(DiffParams {
            map: &map,
            source: 0,
            stride: STRIDE,
            rect,
            previous: previous.map_or(&[], |rows| rows.as_slice()),
            previous_arc: previous,
            epoch: 0,
            allow_abort: true,
        })
        .expect("readable")
    };
    let baseline = diff(None).hashes;
    // Arms the thread-local hash scratch.
    diff(Some(&baseline));

    let unchanged = count_allocs(|| {
        for _ in 0..100 {
            let found = diff(Some(&baseline));
            assert!(Arc::ptr_eq(&found.hashes, &baseline));
            assert!(found.bands.as_ref().is_some_and(Vec::is_empty));
        }
    });
    assert_eq!(unchanged, 0, "unchanged frame");

    backing.fill_pixels(0, SIDE, 0xff00_1122);
    let changed = count_allocs(|| assert!(diff(Some(&baseline)).bands.is_some()));
    println!("allocations of a frame with one changed row: {changed}");
    assert!(changed > 0, "a changed frame builds a new row table");
}
