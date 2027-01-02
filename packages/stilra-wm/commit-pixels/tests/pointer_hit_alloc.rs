//! Allocation counts of the pointer hit test a motion event runs.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_thread_allocations};
use wm_core_api::layout::Rect;
use wm_focus::hit::PointerHitStateParent as _;
use wm_testbed::Scene;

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

/// One test: the counter is process wide, so parallel tests would count each other.
#[test]
fn pointer_hit_tests_allocate_nothing() {
    let mut scene = Scene::new(1);

    for id in 0..8 {
        let index = scene.surface(0, id + 2);
        let surface = &mut scene.state.surfaces[index];
        surface.mapped = true;
        surface.rect = Some(Rect::new(id as i32 * 200, 0, 300, 300));
    }

    let state = &scene.state;
    let inside = count_allocs(|| {
        for step in 0..1000 {
            let point = (f64::from(step % 100), 50.0);
            assert!(state.surface_at(point, None).is_some());
        }
    });
    let across = count_allocs(|| {
        for step in 0..1000 {
            let point = (f64::from(step % 8 * 200 + 150), 50.0);
            assert!(state.surface_at(point, None).is_some());
        }
    });
    let nothing = count_allocs(|| assert!(state.surface_at((50.0, 900.0), None).is_none()));
    println!("inside={inside} across={across} nothing={nothing}");
    assert_eq!((inside, across, nothing), (0, 0, 0));
}
