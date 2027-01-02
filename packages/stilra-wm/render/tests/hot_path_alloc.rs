//! Isolated process proving the per-frame callback check allocates nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_core_api::layout::Rect;
use wm_render::frame_callbacks::FrameCallbacksState as _;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_callback_checks_do_not_allocate() {
    let (_display, mut state, _client) = wm_testbed::cursor_state();
    state.pointer.cursor.source = None;

    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.rect = Some(Rect::new(index as i32 * 32, 0, 16, 16));
        surface.image.w = 16;
        surface.image.h = 16;
        surface.image.alpha = false;
        surface.order.layer = index as i8;
        surface.order.root = None;
    }

    let mut frame = || {
        // A damaged frame, then the callback-only check of an idle one.
        state.dirty.add(Rect::new(0, 0, 8, 8));
        state.dirty.clear();
        let check = state.pending_callback_check().expect("waiting callbacks");
        assert!(check.callbacks_only);
        check.recycle(&state);
        state.callbacks.occlusion.recycle(state.occluded_ids());
    };

    // The first turn grows the reused buffers.
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
