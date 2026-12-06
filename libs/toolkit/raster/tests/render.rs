use stilra_raster::{Canvas, Cap, FillRule, Mask, Path, Rect};

/// Assert that total mask coverage, in pixels, is within 0.5% of `expected`.
fn assert_coverage(mask: &Mask, expected: f64) {
    let measured = mask
        .pixels
        .iter()
        .map(|&alpha| f64::from(alpha) / 255.)
        .sum::<f64>();

    assert!(
        (measured - expected).abs() <= 0.005 * expected,
        "{measured} vs {expected}"
    );
}

#[test]
fn shape_coverage() {
    let mut mask = Mask::new(100, 100);
    let mut path = Path::new();

    // Circle of radius 30.
    path.circle(42.4, 43.2, 30.);
    mask.fill(&path, FillRule::NonZero);
    assert_coverage(&mask, 900. * std::f64::consts::PI);

    // Two 40x30 rectangles overlapping by 20x30: union, then even-odd hole.
    path.clear();

    for x in [5.2, 25.2] {
        path.rounded_rect(x, 5.25, 40., 30., [0.; 4]);
    }

    mask.fill(&path, FillRule::NonZero);
    assert_coverage(&mask, 1800.);
    mask.fill(&path, FillRule::EvenOdd);
    assert_coverage(&mask, 1200.);

    // Line of length 50 stroked 8 wide, with and without round caps.
    path.clear();
    path.move_to(21.3, 25.7);
    path.line_to(61.3, 55.7);
    mask.stroke(&path, 8., Cap::Butt);
    assert_coverage(&mask, 400.);
    mask.stroke(&path, 8., Cap::Round);
    assert_coverage(&mask, 400. + 16. * std::f64::consts::PI);

    // Self-intersecting bow tie: two triangles of area 400.
    path.clear();
    path.move_to(10., 10.);
    path.line_to(50., 50.);
    path.line_to(10., 50.);
    path.line_to(50., 10.);
    mask.fill(&path, FillRule::EvenOdd);
    assert_coverage(&mask, 800.);
}

#[test]
fn draw_premultiplied_blends_and_clips_without_resampling() {
    let mut pixels = vec![0xff000000u32; 4 * 2];
    let mut canvas = Canvas::new(&mut pixels, 4, 2, 4);
    canvas.set_clip(Rect::new(1, 0, 2, 2));
    // Opaque red, transparent, half-alpha white (premultiplied), opaque blue.
    let source = [0xffff0000, 0x00000000, 0x80808080, 0xff0000ff];
    canvas.draw_premultiplied(&source, 2, 2, 0, 0);

    // Column 0 is clipped away; column 1 shows the second source column.
    assert_eq!(pixels[0], 0xff000000);
    assert_eq!(pixels[1], 0xff000000);
    assert_eq!(pixels[4], 0xff000000);
    assert_eq!(pixels[5], 0xff0000ff);
    assert_eq!(pixels[2], 0xff000000);
}

#[test]
fn draw_premultiplied_source_over_partial_alpha() {
    let mut pixels = vec![0xff000000u32];
    let mut canvas = Canvas::new(&mut pixels, 1, 1, 1);
    canvas.draw_premultiplied(&[0x80808080], 1, 1, 0, 0);
    assert_eq!(pixels[0] >> 24, 255);
    assert!((0x7f..=0x81).contains(&(pixels[0] & 255)));
}
