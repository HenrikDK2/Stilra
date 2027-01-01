use wm_core::layout::Rect;
use wm_focus::place::{PlaceState as _, surface_index_capacity};

#[stilra_unit::test]
fn position_children_reuses_index_without_stale_entries() {
    let (_display, mut state, _connection) = crate::testing::pass::subsurface::pair();
    let child_obj = state.surfaces[1].obj.clone();

    state.surfaces[0].rect = Some(Rect::new(10, 20, 100, 100));
    state.surfaces[0].order.layer = 1;
    state.surfaces[1].mapped = true;
    state.surfaces[1].image.w = 30;
    state.surfaces[1].image.h = 40;

    state.position_children();
    assert_eq!(state.surfaces[1].rect, Some(Rect::new(10, 20, 30, 40)));
    assert_eq!(state.surfaces[1].order.layer, 1);

    let capacity = surface_index_capacity();
    state.dirty.clear();
    state.position_children();
    assert!(state.dirty.is_empty(), "unchanged call must not dirty");
    assert_eq!(
        surface_index_capacity(),
        capacity,
        "index must retain capacity across commits"
    );

    // Removing the parent must not match a stale index entry.
    state.surfaces.retain(|surface| surface.obj == child_obj);
    state.position_children();
    assert_eq!(state.surfaces[0].rect, None);
    assert_eq!(state.surfaces[0].order.layer, 0);
}
