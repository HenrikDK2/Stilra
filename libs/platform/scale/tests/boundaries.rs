use stilra_scale::{Rect, Region, Scale};

#[test]
fn fractional_rounding_keeps_touching_negative_edges_aligned() {
    let scale = Scale::from_units(150);
    assert_eq!(scale.physical_span(-2, 1), (-2, 1));
    assert_eq!(scale.physical_span(-1, 1), (-1, 1));
    assert_eq!(scale.physical_span(0, 0), (0, 0));
    assert_eq!(scale.crop_span(-2, 4, (4, 5)), Some((0, 3)));
    assert_eq!(scale.crop_span(4, 1, (4, 5)), None);
}

#[test]
fn scales_clamp_and_pixel_conversion_saturates() {
    assert_eq!(Scale::from_units(0), Scale::ONE);
    let tiny = Scale::from_units(1);
    assert_eq!(tiny.units(), 60);
    assert_eq!(tiny.physical(1), 1);
    assert_eq!(Scale::from_units(59).units(), 60);
    let largest = Scale::from_units(u32::MAX);
    assert_eq!(largest, Scale::from_integer(16));
    assert_eq!(largest, Scale::from_integer(i32::MAX));
    assert_eq!(largest.physical(i32::MIN), i32::MIN);
    assert_eq!(largest.physical(i32::MAX), i32::MAX);
    assert_eq!(largest.physical_span(i32::MAX, 1), (i32::MAX, 0));
}

#[test]
fn region_subtraction_distinguishes_touching_edges_and_one_pixel_holes() {
    let bounds = Rect::new(-2, -2, 4, 4);
    let mut region = Region::default();
    region.add(Rect::new(0, 0, 0, 1));
    assert!(region.is_empty());
    region.add(bounds);
    region.subtract(Rect::new(2, -2, 1, 4));
    assert!(region.covers(bounds));
    let hole = Rect::new(-1, -1, 1, 1);
    region.subtract(hole);
    region.cache_coverage(bounds);
    assert!(!region.covers(bounds));
    region.add(hole);
    region.cache_coverage(bounds);
    assert!(region.covers(bounds));
}

#[test]
fn rectangle_insets_preserve_normal_geometry_and_saturate_at_limits() {
    for (rect, border, expected) in [
        (Rect::new(10, 20, 40, 30), 2, Rect::new(12, 22, 36, 26)),
        (Rect::new(10, 20, 40, 30), -2, Rect::new(8, 18, 44, 34)),
        (
            Rect::new(i32::MIN, i32::MAX, i32::MAX, i32::MAX),
            -2,
            Rect::new(i32::MIN, i32::MAX - 2, i32::MAX, i32::MAX),
        ),
        (
            Rect::new(i32::MAX, i32::MIN, 20, 20),
            2,
            Rect::new(i32::MAX, i32::MIN + 2, 16, 16),
        ),
        (
            Rect::new(0, 0, 10, 10),
            i32::MIN,
            Rect::new(i32::MIN, i32::MIN, i32::MAX, i32::MAX),
        ),
        (
            Rect::new(0, 0, i32::MAX, i32::MAX),
            i32::MAX,
            Rect::new(i32::MAX, i32::MAX, 0, 0),
        ),
    ] {
        assert_eq!(rect.inset_by(border), expected);
    }
}
