use super::place;
use wm_core_api::layout::Rect;

#[test]
fn place_handles_extreme_cursor_coordinates_without_overflow() {
    let bounds = Rect::new(0, 0, 1920, 1080);
    let placed = place(Rect::new(i32::MAX, i32::MAX, 100, 100), (200, 100), bounds);
    assert_eq!(placed.x, 1720);
    assert_eq!(placed.w, 200);
    assert_eq!(placed.h, 100);

    let placed_min = place(Rect::new(i32::MIN, i32::MIN, 10, 10), (200, 100), bounds);
    assert_eq!(placed_min.x, 0);
}
