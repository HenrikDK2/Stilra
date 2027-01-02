//! Integer-boundary coverage stays in the pure geometry helper.
use wm_core::layout::Rect;
use wm_input_base::input::pointer::constrain::confined_position;

#[stilra_unit::test]
fn confinement_preserves_fractional_points_and_last_pixel_edges() {
    let rect = Rect::new(-20, 10, 40, 30);
    assert_eq!(
        confined_position(rect, (-10.5, 23.25)),
        Some((-10.5, 23.25))
    );
    assert_eq!(confined_position(rect, (-50.0, 60.0)), Some((-20.0, 39.0)));
    assert_eq!(
        confined_position(Rect::new(2, 3, 1, 1), (20.0, 30.0)),
        Some((2.0, 3.0))
    );
}

#[stilra_unit::test]
fn integer_boundary_rectangles_keep_their_mathematical_edges() {
    let high = f64::from(i32::MAX);
    let low = f64::from(i32::MIN);
    assert_eq!(
        confined_position(
            Rect::new(i32::MAX - 2, i32::MAX - 3, 10, 12),
            (high + 20.0, high + 20.0)
        ),
        Some((high + 7.0, high + 8.0)),
    );
    assert_eq!(
        confined_position(Rect::new(i32::MAX, i32::MAX, 1, 1), (high, high)),
        Some((high, high))
    );
    assert_eq!(
        confined_position(Rect::new(i32::MIN, i32::MIN, 2, 3), (low - 1.0, low - 1.0)),
        Some((low, low))
    );
}

#[stilra_unit::test]
fn empty_rectangles_have_no_confinement_position() {
    for rect in [
        Rect::new(0, 0, 0, 5),
        Rect::new(0, 0, 5, 0),
        Rect::new(0, 0, -1, 5),
        Rect::new(0, 0, 5, -1),
    ] {
        assert_eq!(confined_position(rect, (1.0, 2.0)), None);
    }
}
