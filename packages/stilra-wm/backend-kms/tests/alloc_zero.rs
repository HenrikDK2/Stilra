//! Isolated process proving the page-flip submission bookkeeping allocates nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_backend_kms::flip::Retry;
use wm_scanout_model::flip_mode::FlipMode;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_flip_submission_does_not_allocate() {
    let mut retry = Retry::default();
    let mut sequence = 0;

    let mut flip = || {
        sequence += 1;

        for asynchronous in [false, true] {
            let mut mode = FlipMode::Vsync;
            let sent = retry.submit(&mut mode, sequence, asynchronous, |_, _| Ok(()));
            assert!(sent.is_ok());
        }

        assert!(!retry.defers(false, false));
    };

    flip();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| flip());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
