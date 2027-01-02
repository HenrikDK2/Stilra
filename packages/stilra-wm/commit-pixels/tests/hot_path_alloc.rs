//! Allocation counts of the commit fast path for a commit that only asks for a frame.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_thread_allocations};
use wayland_server::protocol::wl_callback::WlCallback;
use wm_commit_pixels::fast::FastStateOps as _;
use wm_core_api::layout::Rect;
use wm_state::State;
use wm_testbed::{Scene, SurfaceData};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(mut work: impl FnMut()) -> u64 {
    let (before, _) = allocation_totals();
    count_thread_allocations(true);
    work();
    count_thread_allocations(false);
    let (after, _) = allocation_totals();

    after - before
}

/// One test: the counting thread is a process-wide choice, so parallel tests would take it
/// from each other.
#[test]
fn a_callback_only_commit_allocates_nothing() {
    let mut scene = Scene::new(1);
    let index = scene.surface(0, 2);
    let callback = scene.clients[0]
        .0
        .create_resource::<WlCallback, SurfaceData, State>(&scene.display.handle(), 1, SurfaceData)
        .expect("callback");
    let scale = scene.state.outputs[0].scale;
    let surface = &mut scene.state.surfaces[index];
    surface.scale = scale;
    surface.decoration.scale = scale;
    surface.mapped = true;
    surface.staged.dirty = false;
    surface.xwayland.role = true;
    surface.rect = Some(Rect::new(0, 0, 200, 200));
    surface.frames.callbacks.push(callback);

    let commits = count_allocs(|| {
        for _ in 0..1000 {
            assert!(scene.state.callbacks_only(index));
            scene.state.commit_callbacks(index);
        }
    });
    assert_eq!(commits, 0, "callback-only commit");
}
