use wm_core::layout::Rect;
use wm_focus::hit::{PointerHitState as _, PointerHitStateParent as _, uncached_surface_at};

#[stilra_unit::test]
fn cached_surface_at_matches_uncached_and_respects_occluders_and_invalidation() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    state.surfaces[0].mapped = true;
    state.surfaces[0].rect = Some(Rect::new(0, 0, 500, 500));
    state.surfaces[0].order.layer = 0;
    state.surfaces[1].mapped = true;
    state.surfaces[1].rect = Some(Rect::new(200, 200, 100, 100));
    state.surfaces[1].order.layer = 1;
    state.invalidate_hit_cache();

    // Probe points across both unoccluded and occluded regions; cached must always match uncached.
    let points = [
        (50.0, 50.0),
        (100.0, 100.0),
        (199.0, 250.0),
        (250.0, 250.0),
        (299.0, 299.0),
        (300.0, 250.0),
        (450.0, 450.0),
        (600.0, 600.0),
    ];

    for point in points {
        let cached = state.surface_at(point, None).map(|s| s.id);
        let uncached = uncached_surface_at(&state, point).map(|s| s.id);
        assert_eq!(cached, uncached, "mismatch at {point:?}");
    }

    // Verify cache populates on unoccluded surface and invalidates when geometry/stack changes.
    let id0 = state.surfaces[0].id;
    let id1 = state.surfaces[1].id;
    assert_eq!(
        state.surface_at((50.0, 50.0), None).map(|s| s.id),
        Some(id0)
    );
    assert!(state.pointer.motion.hit_cache.entry.get().is_some());

    // Move higher-stacking surface over (50, 50) and invalidate.
    state.surfaces[1].rect = Some(Rect::new(0, 0, 100, 100));
    state.invalidate_hit_cache();
    assert_eq!(
        state.surface_at((50.0, 50.0), None).map(|s| s.id),
        Some(id1)
    );
    assert_eq!(
        uncached_surface_at(&state, (50.0, 50.0)).map(|s| s.id),
        Some(id1)
    );
}
