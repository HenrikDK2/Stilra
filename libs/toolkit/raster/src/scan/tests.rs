use crate::{Cap, FillRule, Mask, Path};

/// The working buffers of a mask that was drawn into.
fn scratch(mask: &Mask) -> &crate::path::Scratch {
    mask.scratch.as_ref().expect("the mask was drawn into")
}

thread_local! {
    pub(super) static SORT_COST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Builds a path with `pairs * 2` edges that mutually cross at distinct y values inside
/// `y = 0..height`, approximating a hostile crossing-segments SVG payload.
fn crossing_mesh(pairs: usize, width: f32, height: f32) -> Path {
    let mut path = Path::new();
    let step = width / pairs as f32;

    for i in 0..pairs {
        let top_x = i as f32 * step;
        let jitter = ((i * 29) % 101) as f32 * 0.02 - 1.0;
        let bottom_x = (width - top_x + jitter).clamp(0.0, width);
        let sliver = 0.05;

        path.move_to(top_x, 0.0);
        path.line_to(bottom_x, height);
        path.line_to(bottom_x + sliver, height);
        path.line_to(top_x + sliver, 0.0);
        path.close();
    }

    path
}

#[test]
fn hostile_crossing_segments_exhaust_budget_with_bounded_sorts() {
    // 4000 mutually crossing edges inside a single pixel row (y = 0..1).
    let path = crossing_mesh(2000, 16.0, 1.0);
    let mut mask = Mask::new(16, 16);
    mask.limit_curve_points(2 << 20);

    SORT_COST.set(0);
    mask.fill(&path, FillRule::NonZero);

    assert!(
        mask.curve_points_exhausted(),
        "hostile crossing mesh must exhaust shared Scan::allowance"
    );
    assert!(
        scratch(&mask).scan.strips.is_empty(),
        "strips stack must be empty after early abort"
    );
    assert!(
        (1..=2 << 20).contains(&SORT_COST.get()),
        "{}",
        SORT_COST.get()
    );
}

#[test]
fn unbudgeted_hostile_crossing_segments_degrade_with_bounded_sorts() {
    // Same hostile mesh without `limit_curve_points` (e.g. font/UI callers).
    let path = crossing_mesh(2000, 16.0, 1.0);
    let mut mask = Mask::new(16, 16);

    SORT_COST.set(0);
    mask.fill(&path, FillRule::NonZero);

    assert!(scratch(&mask).scan.strips.is_empty());
    assert!(
        scratch(&mask).scan.strips.capacity() <= super::rasterizer::MAX_ROW_CROSSING_SPLITS * 4,
        "strips stack grew unexpectedly to capacity {}",
        scratch(&mask).scan.strips.capacity()
    );
    assert!(
        mask.pixels[..16].iter().any(|&coverage| coverage > 0),
        "midpoint fallback should still produce coverage on row 0"
    );
    assert!(
        (1..=(2 * super::rasterizer::MAX_ROW_CROSSING_SPLITS + 1) * 4000 * 12)
            .contains(&SORT_COST.get()),
        "{}",
        SORT_COST.get()
    );
}

#[test]
fn per_row_crossing_cap_degrades_to_midpoint_and_charges_allowance() {
    // 100 crossing ribbons (200 active edges) have ~19k pairwise crossings in row 0,
    // exceeding MAX_ROW_CROSSING_SPLITS (64) without exhausting the 2M document budget.
    let path = crossing_mesh(100, 16.0, 1.0);
    let initial_budget = 2 << 20;
    let mut mask = Mask::new(16, 16);
    mask.limit_curve_points(initial_budget);

    mask.fill(&path, FillRule::NonZero);

    assert!(!mask.curve_points_exhausted());
    let remaining = scratch(&mask)
        .scan
        .allowance
        .expect("allowance remains set");
    // 200 edges alone would only spend ~200; crossing splits must spend much more.
    assert!(
        initial_budget - remaining > 50_000,
        "expected crossing splits to charge allowance, spent only {}",
        initial_budget - remaining
    );
    assert!(scratch(&mask).scan.strips.is_empty());
    assert!(mask.pixels[..16].iter().any(|&coverage| coverage > 0));
}

#[test]
fn reused_mask_renders_cleanly_after_exhausted_fill() {
    let hostile = crossing_mesh(2000, 16.0, 1.0);
    let mut mask = Mask::new(16, 16);
    mask.limit_curve_points(2 << 20);
    mask.fill(&hostile, FillRule::NonZero);
    assert!(mask.curve_points_exhausted());

    // Reset allowance and reuse the same Mask for a normal rectangle.
    mask.limit_curve_points(1 << 20);
    let mut rect = Path::new();
    rect.move_to(2.0, 2.0);
    rect.line_to(6.0, 2.0);
    rect.line_to(6.0, 6.0);
    rect.line_to(2.0, 6.0);
    rect.close();

    mask.fill(&rect, FillRule::NonZero);

    assert!(!mask.curve_points_exhausted());
    assert!(scratch(&mask).scan.strips.is_empty());

    for y in 0..16 {
        for x in 0..16 {
            let expected = if (2..6).contains(&x) && (2..6).contains(&y) {
                255
            } else {
                0
            };
            assert_eq!(mask.pixels[y * 16 + x], expected, "pixel ({x}, {y})");
        }
    }
}

#[test]
fn normal_diagonal_and_bowtie_accuracy_preserved() {
    // 1. Exact diagonal triangle: (0, 0) -> (8, 0) -> (8, 8).
    let mut triangle = Path::new();
    triangle.move_to(0.0, 0.0);
    triangle.line_to(8.0, 0.0);
    triangle.line_to(8.0, 8.0);
    triangle.close();

    let mut mask = Mask::new(8, 8);
    mask.fill(&triangle, FillRule::NonZero);

    for y in 0..8 {
        for x in 0..8 {
            let pixel = mask.pixels[y * 8 + x];
            if x > y {
                assert_eq!(pixel, 255, "above diagonal ({x}, {y})");
            } else if x < y {
                assert_eq!(pixel, 0, "below diagonal ({x}, {y})");
            } else {
                assert_eq!(pixel, 128, "on diagonal ({x}, {y})");
            }
        }
    }

    // 2. Self-intersecting hourglass/bowtie crossing at (4.0, 4.0):
    // top edge (0,0)-(8,0), diagonal (8,0)-(0,8), bottom edge (0,8)-(8,8), diagonal (8,8)-(0,0).
    let mut bowtie = Path::new();
    bowtie.move_to(0.0, 0.0);
    bowtie.line_to(8.0, 0.0);
    bowtie.line_to(0.0, 8.0);
    bowtie.line_to(8.0, 8.0);
    bowtie.close();

    mask.fill(&bowtie, FillRule::EvenOdd);

    // Top-center and bottom-center triangles are filled; left/right wedges are empty.
    assert_eq!(mask.pixels[4], 255); // (4, 0)
    assert_eq!(mask.pixels[7 * 8 + 4], 255); // (4, 7)
    assert_eq!(mask.pixels[4 * 8], 0); // (0, 4)
    assert_eq!(mask.pixels[4 * 8 + 7], 0); // (7, 4)
    // Crossing corner pixels (3, 3), (4, 3), (3, 4), (4, 4) are exact half-pixels (128).
    for (x, y) in [(3, 3), (4, 3), (3, 4), (4, 4)] {
        assert_eq!(mask.pixels[y * 8 + x], 128, "bowtie crossing ({x}, {y})");
    }
}

#[test]
fn exhausted_allowance_aborts_fill_and_stroke_cleanly() {
    let mut path = Path::new();
    path.move_to(1.0, 1.0);
    path.line_to(7.0, 7.0);
    path.line_to(1.0, 7.0);
    path.close();

    let mut mask = Mask::new(8, 8);
    mask.pixels.fill(255);
    mask.limit_curve_points(0);

    mask.fill(&path, FillRule::NonZero);
    assert!(mask.curve_points_exhausted());
    assert!(mask.pixels.iter().all(|&p| p == 0));

    mask.pixels.fill(255);
    mask.stroke(&path, 2.0, Cap::Round);
    assert!(mask.curve_points_exhausted());
    assert!(mask.pixels.iter().all(|&p| p == 0));
    assert!(
        scratch(&mask).stroke.outline.commands.is_empty(),
        "exhausted stroke must return before constructing outline commands"
    );
}

#[test]
fn non_crossing_dense_vertex_row_is_budgeted() {
    // 1500 parallel sloped ribbons spanning y = 0..1 plus 500 tiny vertex steps inside y = 0..1.
    let mut path = Path::new();
    for i in 0..750 {
        let x = i as f32 * 0.02;
        path.move_to(x, 0.0);
        path.line_to(x + 0.005, 1.0);
        path.line_to(x + 0.01, 1.0);
        path.line_to(x + 0.005, 0.0);
        path.close();
    }
    for i in 1..=500 {
        let y = i as f32 / 501.0;
        path.move_to(15.0, y);
        path.line_to(15.5, y + 0.0005);
        path.line_to(15.0, y + 0.0005);
        path.close();
    }

    let mut mask = Mask::new(16, 16);
    mask.limit_curve_points(2 << 20);

    SORT_COST.set(0);
    mask.fill(&path, FillRule::NonZero);

    assert!(mask.curve_points_exhausted());
    assert!(
        (1..=2 << 20).contains(&SORT_COST.get()),
        "{}",
        SORT_COST.get()
    );
}

/// The area of a simple polygon inside one pixel, as a mask byte: the polygon is cut at each of
/// the pixel's sides. It shares nothing with the scanline fill.
fn pixel_coverage(polygon: &[(f64, f64)], x: usize, y: usize) -> u8 {
    let mut points = polygon.to_vec();
    for (axis, bound, side) in [
        (0, x as f64, 1.),
        (0, x as f64 + 1., -1.),
        (1, y as f64, 1.),
        (1, y as f64 + 1., -1.),
    ] {
        let inside = |p: (f64, f64)| side * (if axis == 0 { p.0 } else { p.1 } - bound);
        let previous = points.iter().cycle().skip(points.len().saturating_sub(1));
        let mut kept = Vec::new();
        for (&a, &b) in previous.zip(&points) {
            let (from, to) = (inside(a), inside(b));
            if (from < 0.) != (to < 0.) {
                let t = from / (from - to);
                kept.push((a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)));
            }
            if to >= 0. {
                kept.push(b);
            }
        }
        points = kept;
    }
    let next = points.iter().cycle().skip(1);
    let twice: f64 = points
        .iter()
        .zip(next)
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum();
    ((twice.abs() * 0.5).min(1.) * 255. + 0.5) as u8
}

/// Columns beside the path are neither cleared nor stored; every pixel still has its coverage.
#[test]
fn a_fill_stores_the_coverage_of_every_column_it_inks() {
    let (width, height) = (61, 40);
    let mut mask = Mask::new(width, height);

    for (left, right, inked) in [
        (5.3, 20., 5..20),
        (0., 9.7, 0..10),
        (41., 61., 41..61),
        (-8., 3.2, 0..4),
        (50.5, 90., 50..61),
        (70., 80., 61..61),
    ] {
        let corners: [(f32, f32); 4] = [(left, 3.2), (right, 9.), (right, 31.7), (left + 0.5, 22.)];
        let mut path = Path::new();
        path.move_to(corners[0].0, corners[0].1);
        for &(x, y) in &corners[1..] {
            path.line_to(x, y);
        }
        path.close();
        let polygon = corners.map(|(x, y)| (f64::from(x), f64::from(y)));

        // The mask is reused, so stale columns would show.
        assert_eq!(mask.fill(&path, FillRule::NonZero), inked);
        for (i, &stored) in mask.pixels.iter().enumerate() {
            let expected = pixel_coverage(&polygon, i % width, i / width);
            assert!(
                stored.abs_diff(expected) <= 1,
                "{left}..{right} at {},{}: {stored} for {expected}",
                i % width,
                i / width
            );
        }
        assert!(inked.is_empty() || mask.pixels.contains(&255));
    }
}

#[test]
fn partly_covered_columns_at_both_ends_of_a_span_are_stored() {
    let mut path = Path::new();
    path.move_to(1.25, 0.);
    path.line_to(6.5, 0.);
    path.line_to(6.5, 2.);
    path.line_to(1.25, 2.);
    path.close();
    let mut mask = Mask::new(9, 2);
    mask.fill(&path, FillRule::NonZero);
    assert_eq!(
        mask.pixels,
        [0, 191, 255, 255, 255, 255, 128, 0, 0].repeat(2)
    );
}

#[test]
fn stroke_allowance_survives_scratch_release_and_stops_before_retracing() {
    let mut mask = Mask::new(8, 8);
    let mut path = Path::new();
    for _ in 0..1000 {
        path.move_to(1., 1.);
        path.line_to(6., 6.);
    }
    mask.limit_curve_points(32);
    mask.release_scratch();
    mask.stroke(&path, 1., Cap::Butt);
    assert!(mask.curve_points_exhausted());
    assert!(scratch(&mask).stroke.outline.commands.len() <= 32);
    mask.release_scratch();
    mask.fill(&path, FillRule::NonZero);
    assert!(mask.curve_points_exhausted());
    assert_eq!(mask.pixels, [0; 64]);
}
