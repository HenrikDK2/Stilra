//! Isolated process proving flip submission allocates nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_backend_kms::flip::Retry;
use wm_kms_api::phase::Phase;
use wm_scanout_model::flip_mode::FlipMode;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_flip_submission_does_not_allocate() {
    let mut retry = Retry::default();
    let mut mode = FlipMode::Vsync;
    let mut seq = 0;
    let mut frame = || {
        seq += 1;
        assert!(retry.ready(Phase::Active, false));
        retry
            .submit(&mut mode, seq, seq % 2 == 0, |_, _| Ok(()))
            .unwrap();
        assert!(!retry.defers(false, false));
    };

    // The first turn grows the reused buffers.
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
