//! Isolated process proving the per-commit helpers allocate nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use stilra_sys::event::Poll;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_commit_model::{
    fallback::Fallback,
    readback::Retry,
    release::{Held, OrphanCopy},
    sync::BufferSync,
    timing::SurfaceTiming,
};
use wm_commit_model::{hints::Tearing, representation::RepresentationState};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

struct Nothing;

struct NoCopy;

impl OrphanCopy for NoCopy {
    fn ready(&mut self, _: &Poll, _: &mut Retry) -> std::io::Result<bool> {
        Ok(true)
    }
}

impl Held for Nothing {
    fn holds(&mut self, _: &WlBuffer) -> bool {
        false
    }
}

#[test]
fn warm_helpers_do_not_allocate() {
    let poll = Poll::new().unwrap();
    let mut sync = BufferSync::<NoCopy>::new().unwrap();
    let mut timing = SurfaceTiming::default();
    let mut hints = (
        Tearing::default(),
        RepresentationState::default(),
        Fallback::default(),
    );
    let mut frame = || {
        sync.release.reap_copies(&poll, &mut sync.readback);
        assert!(!sync.release.pending());
        sync.release.with(Some(1), |release| release.submit());
        sync.release.retire(None);
        sync.release.release_submitted(&mut Nothing);

        // The commit path itself.
        assert!(sync.scheduler.expired().is_ok_and(|expired| expired));
        sync.scheduler.arm(&poll, None).unwrap();

        // Timing, hints and placeholders of a surface.
        assert!(timing.idle());
        assert!(
            timing
                .slot(false)
                .deadline(&SurfaceTiming::default(), true)
                .is_none()
        );
        *hints.0.commit_slot(false) = Some(true);
        hints.1.cache();
        assert!(hints.1.next() == hints.1.current());
        assert!(!hints.2.replace(false));
    };

    // The first turn grows the per-monitor queue list.
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
