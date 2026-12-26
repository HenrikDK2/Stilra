use super::scratch;
use crate::{Cap, FillRule, Mask, Path};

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
    // Exhaustion clears the partial outline, but its allocation still records
    // how far the tracer got. Allow one capacity doubling at the boundary.
    let commands = &scratch(&mask).stroke.outline.commands;
    assert!(
        (1..=64).contains(&commands.capacity()),
        "outline capacity {}",
        commands.capacity()
    );
    assert!(commands.is_empty());
    mask.release_scratch();
    mask.fill(&path, FillRule::NonZero);
    assert!(mask.curve_points_exhausted());
    assert_eq!(mask.pixels, [0; 64]);
}
