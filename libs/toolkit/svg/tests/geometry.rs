//! Shapes, path commands, strokes and transforms.

mod common;

use common::*;

#[test]
fn circle_ellipse_and_polygons() {
    let pixmap = draw(
        r##"<circle cx="4" cy="4" r="3" fill="red"/>
<ellipse cx="12" cy="4" rx="3" ry="2" fill="lime"/>
<polygon points="2,14 8,14 5,9" fill="blue"/>
<polyline points="10,9 14,9 14,14" fill="none" stroke="red" stroke-width="2"/>"##,
    );
    assert_pixel(&pixmap, 4, 4, RED);
    assert_pixel(&pixmap, 0, 0, CLEAR);
    assert_pixel(&pixmap, 12, 4, GREEN);
    assert_pixel(&pixmap, 12, 7, CLEAR);
    assert_pixel(&pixmap, 5, 12, BLUE);
    assert_pixel(&pixmap, 2, 9, CLEAR);
    assert_pixel(&pixmap, 12, 9, RED);
    assert_pixel(&pixmap, 11, 12, CLEAR);
}

#[test]
fn absolute_and_relative_line_commands() {
    let pixmap = draw("<path fill=\"red\" d=\"M2 2 H8 V8 h-6 z M10 10 l4 0 0 4 -4 0 z\"/>");
    assert_pixel(&pixmap, 5, 5, RED);
    assert_pixel(&pixmap, 12, 12, RED);
    assert_pixel(&pixmap, 9, 5, CLEAR);
}

#[test]
fn arcs_draw_full_circles() {
    let pixmap = draw("<path fill=\"red\" d=\"M2 8 a6 6 0 1 0 12 0 a6 6 0 1 0 -12 0 z\"/>");
    assert_pixel(&pixmap, 8, 8, RED);
    assert_pixel(&pixmap, 3, 8, RED);
    assert_pixel(&pixmap, 1, 1, CLEAR);
    assert_pixel(&pixmap, 14, 14, CLEAR);
}

#[test]
fn arc_flags_choose_the_large_or_small_side() {
    let small = draw("<path fill=\"red\" d=\"M2 8 A 6 6 0 0 1 14 8 z\"/>");
    assert_pixel(&small, 8, 5, RED);
    assert_pixel(&small, 8, 11, CLEAR);
    let large = draw("<path fill=\"red\" d=\"M2 8 A 6 6 0 0 0 14 8 z\"/>");
    assert_pixel(&large, 8, 11, RED);
    assert_pixel(&large, 8, 5, CLEAR);
}

#[test]
fn compact_arc_flags_without_separators() {
    let pixmap = draw("<path fill=\"red\" d=\"M2 8a6 6 0 1012 0a6 6 0 10-12 0z\"/>");
    assert_pixel(&pixmap, 8, 8, RED);
}

#[test]
fn curves_and_smooth_continuations() {
    let cubic = draw("<path fill=\"red\" d=\"M0 16 C0 0 16 0 16 16 z\"/>");
    assert_pixel(&cubic, 8, 12, RED);
    assert_pixel(&cubic, 8, 2, CLEAR);
    assert_pixel(&cubic, 1, 3, CLEAR);

    let smooth = draw(r##"<path fill="red" d="M0 8 C0 0 8 0 8 8 S16 16 16 8 L16 16 L0 16 z"/>"##);
    assert_pixel(&smooth, 8, 14, RED);
    assert_pixel(&smooth, 12, 2, CLEAR);

    let quad = draw("<path fill=\"red\" d=\"M0 16 Q8 -8 16 16 T32 16 z\"/>");
    assert_pixel(&quad, 8, 12, RED);
    assert_pixel(&quad, 8, 2, CLEAR);
}

#[test]
fn even_odd_makes_holes_and_non_zero_does_not() {
    let square = "M0 0 H16 V16 H0 z M4 4 H12 V12 H4 z";
    let even_odd = draw(&format!(
        "<path fill=\"red\" fill-rule=\"evenodd\" d=\"{square}\"/>"
    ));
    assert_pixel(&even_odd, 8, 8, CLEAR);
    assert_pixel(&even_odd, 2, 2, RED);
    let non_zero = draw(&format!("<path fill=\"red\" d=\"{square}\"/>"));
    assert_pixel(&non_zero, 8, 8, RED);
}

#[test]
fn stroke_draws_the_outline_only() {
    let pixmap = draw(
        r##"<rect x="2" y="2" width="12" height="12" fill="none"
 stroke="blue" stroke-width="2"/>"##,
    );
    assert_pixel(&pixmap, 2, 8, BLUE);
    assert_pixel(&pixmap, 8, 8, CLEAR);
    assert_pixel(&pixmap, 0, 0, CLEAR);
}

#[test]
fn stroke_width_follows_transforms() {
    let pixmap = draw(
        r##"<g transform="scale(2)">
<path d="M0 4 H8" stroke="red" stroke-width="2" fill="none"/>
</g>"##,
    );
    assert_pixel(&pixmap, 8, 6, RED);
    assert_pixel(&pixmap, 8, 9, RED);
    assert_pixel(&pixmap, 8, 11, CLEAR);
}

#[test]
fn stroke_cap_round_extends_past_the_end() {
    let round =
        draw(r##"<path d="M4 8 H12" stroke="red" stroke-width="4" stroke-linecap="round"/>"##);
    assert!(pixel(&round, 13, 8)[3] > 200);
    let butt = draw("<path d=\"M4 8 H12\" stroke=\"red\" stroke-width=\"4\"/>");
    assert_pixel(&butt, 13, 8, CLEAR);
}

#[test]
fn transforms_translate_scale_rotate_matrix() {
    let pixmap = draw(
        r##"<rect width="4" height="4" fill="red" transform="translate(10 2)"/>
<rect width="2" height="2" fill="lime" transform="scale(2) translate(1 5)"/>
<rect x="10" y="10" width="4" height="4" fill="blue" transform="rotate(45 12 12)"/>
<rect width="2" height="2" fill="red" transform="matrix(1 0 0 1 6 0)"/>"##,
    );
    assert_pixel(&pixmap, 12, 4, RED);
    assert_pixel(&pixmap, 4, 12, GREEN);
    assert_pixel(&pixmap, 12, 12, BLUE);
    // The unrotated corner would be solid.
    assert!(pixel(&pixmap, 10, 10)[3] < 100);
    assert_pixel(&pixmap, 4, 5, CLEAR);
    assert_pixel(&pixmap, 7, 1, RED);
}
