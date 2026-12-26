use super::*;

const RETAINED_LIMIT: usize = 8 << 20;

#[test]
fn changing_geometry_has_bounded_retained_coverage() {
    let mut shapes = Shapes::default();
    for width in 1024..1036 {
        shapes.rounded(width, 1024, 12, 0);
        assert!(shapes.mask_bytes() <= RETAINED_LIMIT);
    }
}

#[test]
fn different_shape_kinds_share_the_retained_budget() {
    let mut shapes = Shapes::default();
    let side = 1536;
    shapes.rounded(side, side, 12, 0);
    shapes.arc(side, 8, 50);
    let bounds = Rect::new(0, 0, side, side);
    let rows = [bounds, Rect::default(), Rect::default()];
    shapes.stacked(rows, bounds, 12, 0);
    shapes.rounded(side, side, 24, 1);
    assert!(shapes.mask_bytes() <= RETAINED_LIMIT);
}

#[test]
fn oversized_coverage_does_not_displace_or_outlive_cached_shapes() {
    let mut shapes = Shapes::default();
    shapes.rounded(64, 64, 12, 0);
    let small = shapes.mask_bytes();
    {
        let mask = shapes.rounded(1024, 8193, 12, 0);
        assert_eq!(mask.pixels.len(), 1024 * 8193);
        assert_eq!(mask.pixels[4096 * 1024 + 512], 255);
    }
    assert_eq!(shapes.mask_bytes(), small);
}

#[test]
fn clear_masks_reclaims_retained_coverage_and_rerenders_cleanly() {
    let mut shapes = Shapes::default();
    let expected = shapes.rounded(128, 64, 12, 0).pixels.clone();
    shapes.arc(96, 6, 65);
    assert!(shapes.mask_bytes() > 0);

    shapes.clear_masks();
    assert_eq!(shapes.mask_bytes(), 0);
    assert_eq!(shapes.rounded(128, 64, 12, 0).pixels, expected);
}

#[test]
fn stacked_coverage_matches_fresh_bounds() {
    let rows = [Rect::new(0, 0, 6, 6); 3];
    let mut shapes = Shapes::default();
    shapes.stacked(rows, rows[0], 2, 0);
    let bounds = Rect::new(0, 0, 10, 9);
    assert_eq!(
        shapes.stacked(rows, bounds, 2, 0).pixels,
        Shapes::default().stacked(rows, bounds, 2, 0).pixels
    );
}
