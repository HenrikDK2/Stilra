//! Renders small hand-written SVG documents and checks pixels.

use shared_svg::{Pixmap, render};

const SIZE: u32 = 16;

fn svg(body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg"
 xmlns:xlink="http://www.w3.org/1999/xlink" width="16" height="16">{body}</svg>"##
    )
}

fn draw(body: &str) -> Pixmap {
    render(&svg(body), SIZE, SIZE).expect("fixture renders")
}

/// Straight-alpha `[red, green, blue, alpha]` at `(x, y)`.
fn pixel(pixmap: &Pixmap, x: u32, y: u32) -> [u32; 4] {
    let value = pixmap.pixels[(y * pixmap.width + x) as usize];
    let alpha = value >> 24;
    let straight = |shift: u32| {
        if alpha == 0 {
            0
        } else {
            (((value >> shift) & 255) * 255 + alpha / 2) / alpha
        }
    };

    [straight(16), straight(8), straight(0), alpha]
}

fn close(actual: [u32; 4], expected: [u32; 4], tolerance: u32) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(&a, e)| a.abs_diff(e) <= tolerance)
}

#[track_caller]
fn assert_pixel(pixmap: &Pixmap, x: u32, y: u32, expected: [u32; 4]) {
    let actual = pixel(pixmap, x, y);
    assert!(
        close(actual, expected, 3),
        "pixel ({x}, {y}) is {actual:?}, expected {expected:?}"
    );
}

const RED: [u32; 4] = [255, 0, 0, 255];
const GREEN: [u32; 4] = [0, 255, 0, 255];
const BLUE: [u32; 4] = [0, 0, 255, 255];
const CLEAR: [u32; 4] = [0, 0, 0, 0];

#[test]
fn rectangle_fill_and_default_black() {
    let pixmap = draw(
        r##"<rect x="4" y="4" width="8" height="8" fill="#ff0000"/>
<rect x="0" y="0" width="2" height="2"/>"##,
    );
    assert_pixel(&pixmap, 8, 8, RED);
    assert_pixel(&pixmap, 1, 1, [0, 0, 0, 255]);
    assert_pixel(&pixmap, 14, 14, CLEAR);
}

#[test]
fn rounded_rectangle_clips_corners() {
    let pixmap = draw("<rect width=\"16\" height=\"16\" rx=\"8\" ry=\"8\" fill=\"red\"/>");
    assert_pixel(&pixmap, 8, 8, RED);
    assert_pixel(&pixmap, 0, 0, CLEAR);
    assert_pixel(&pixmap, 15, 15, CLEAR);
}

#[test]
fn view_box_scales_to_the_output() {
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8">
<rect width="4" height="4" fill="blue"/>
</svg>"##;
    let pixmap = render(source, 16, 16).unwrap();
    assert_pixel(&pixmap, 7, 7, BLUE);
    assert_pixel(&pixmap, 9, 9, CLEAR);
}

#[test]
fn non_square_output_centers_the_drawing() {
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
<rect width="8" height="8" fill="red"/>
</svg>"##;
    let pixmap = render(source, 32, 16).unwrap();
    assert_pixel(&pixmap, 16, 8, RED);
    assert_pixel(&pixmap, 2, 8, CLEAR);
    assert_pixel(&pixmap, 30, 8, CLEAR);
}

#[test]
fn opacity_properties_multiply() {
    let pixmap = draw(
        r##"<rect width="16" height="16" fill="#fff" style="opacity:0.5;fill-opacity:0.5"/>"##,
    );
    assert_pixel(&pixmap, 8, 8, [255, 255, 255, 64]);
}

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
fn linear_gradient_in_bounding_box_units() {
    let pixmap = draw(
        r##"<defs>
<linearGradient id="g">
<stop offset="0" stop-color="#ff0000"/>
<stop offset="1" style="stop-color:#0000ff"/>
</linearGradient>
</defs>
<rect width="16" height="16" fill="url(#g)"/>"##,
    );
    assert!(close(pixel(&pixmap, 0, 8), [247, 0, 8, 255], 12));
    assert!(close(pixel(&pixmap, 15, 8), [8, 0, 247, 255], 12));
    let middle = pixel(&pixmap, 8, 8);
    assert!(middle[0].abs_diff(128) < 16 && middle[2].abs_diff(128) < 16);
}

#[test]
fn linear_gradient_in_user_space_inherits_stops_and_fades() {
    let pixmap = draw(
        r##"<defs>
<linearGradient id="base">
<stop offset="0" stop-color="#00ff00"/>
<stop offset="1" stop-color="#00ff00" stop-opacity="0"/>
</linearGradient>
<linearGradient id="g" xlink:href="#base" gradientUnits="userSpaceOnUse"
 x1="0" y1="0" x2="0" y2="16"/>
</defs>
<rect width="16" height="16" fill="url(#g)"/>"##,
    );
    let top = pixel(&pixmap, 8, 0);
    let bottom = pixel(&pixmap, 8, 15);
    assert!(top[3] > 240 && top[1] > 240, "{top:?}");
    assert!(bottom[3] < 16, "{bottom:?}");
}

#[test]
fn radial_gradient_runs_from_center_to_edge() {
    let pixmap = draw(
        r##"<defs>
<radialGradient id="r" cx="8" cy="8" r="8" gradientUnits="userSpaceOnUse">
<stop offset="0" stop-color="#ffffff"/>
<stop offset="1" stop-color="#000000"/>
</radialGradient>
</defs>
<rect width="16" height="16" fill="url(#r)"/>"##,
    );
    assert!(pixel(&pixmap, 8, 8)[0] > 230);
    assert!(pixel(&pixmap, 8, 0)[0] < 50);
    let between = pixel(&pixmap, 8, 4)[0];
    assert!(between > 80 && between < 180, "{between}");
}

#[test]
fn gradient_transform_moves_the_ramp() {
    let pixmap = draw(
        r##"<defs>
<linearGradient id="g" gradientTransform="translate(0.5 0)">
<stop offset="0" stop-color="#ff0000"/>
<stop offset="1" stop-color="#0000ff"/>
</linearGradient>
</defs>
<rect width="16" height="16" fill="url(#g)"/>"##,
    );
    // The ramp starts at half width, so the left half stays pure red.
    assert_pixel(&pixmap, 3, 8, RED);
    assert!(pixel(&pixmap, 15, 8)[2] > 100);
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

#[test]
fn groups_inherit_style_and_apply_opacity_once() {
    let inherited = draw(
        r##"<g fill="#0000ff">
<rect width="8" height="8"/>
<rect x="8" y="8" width="8" height="8" fill="red"/>
</g>"##,
    );
    assert_pixel(&inherited, 4, 4, BLUE);
    assert_pixel(&inherited, 12, 12, RED);

    // Overlapping children inside one translucent group do not show each other.
    let layered = draw(
        r##"<g opacity="0.5">
<rect width="12" height="12" fill="#fff"/>
<rect x="4" y="4" width="12" height="12" fill="#fff"/>
</g>"##,
    );
    assert_pixel(&layered, 8, 8, [255, 255, 255, 128]);
    assert_pixel(&layered, 2, 2, [255, 255, 255, 128]);
}

#[test]
fn style_blocks_class_rules_and_current_color() {
    let pixmap = draw(
        r##"<defs>
<style type="text/css">.ColorScheme-Text { color:#00ff00; } .Other { color:#ff0000 }</style>
</defs>
<rect class="ColorScheme-Text" style="fill:currentColor" width="8" height="16"/>
<rect class="Other" fill="currentColor" x="8" width="8" height="16"/>"##,
    );
    assert_pixel(&pixmap, 4, 8, GREEN);
    assert_pixel(&pixmap, 12, 8, RED);
}

#[test]
fn rules_override_attributes_and_inline_style_overrides_rules() {
    let pixmap = draw(
        r##"<style>rect { fill: #ff0000 } .a { fill: #00ff00 }</style>
<rect width="8" height="16" fill="#0000ff"/>
<rect class="a" x="8" width="4" height="16"/>
<rect class="a" style="fill:#0000ff" x="12" width="4" height="16"/>"##,
    );
    assert_pixel(&pixmap, 4, 8, RED);
    assert_pixel(&pixmap, 10, 8, GREEN);
    assert_pixel(&pixmap, 14, 8, BLUE);
}

#[test]
fn use_references_with_offset_and_inherits_fill() {
    let pixmap = draw(
        r##"<defs>
<rect id="dot" width="4" height="4"/>
</defs>
<use xlink:href="#dot" x="2" y="2" fill="red"/>
<use href="#dot" x="10" y="10" fill="blue"/>"##,
    );
    assert_pixel(&pixmap, 3, 3, RED);
    assert_pixel(&pixmap, 11, 11, BLUE);
    assert_pixel(&pixmap, 8, 8, CLEAR);
}

#[test]
fn clip_path_limits_the_drawing() {
    let pixmap = draw(
        r##"<defs>
<clipPath id="c">
<rect width="8" height="16"/>
</clipPath>
</defs>
<rect width="16" height="16" fill="red" clip-path="url(#c)"/>"##,
    );
    assert_pixel(&pixmap, 4, 8, RED);
    assert_pixel(&pixmap, 12, 8, CLEAR);
}

#[test]
fn hidden_and_filtered_elements_are_skipped() {
    let pixmap = draw(
        r##"<rect width="16" height="16" display="none"/>
<rect width="16" height="16" style="display:none"/>
<rect width="16" height="16" filter="url(#blur)"/>
<rect width="16" height="16" visibility="hidden"/>"##,
    );
    assert_pixel(&pixmap, 8, 8, CLEAR);
}

#[test]
fn malformed_path_data_keeps_the_valid_prefix() {
    let pixmap = draw("<path fill=\"red\" d=\"M0 0 H8 V8 H0 z M 10 x\"/>");
    assert_pixel(&pixmap, 4, 4, RED);
}

#[test]
fn prolog_comments_cdata_and_entities_are_read() {
    let source = r##"<?xml version="1.0"?>
<!-- icon -->
<!DOCTYPE svg>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">
<style>
<![CDATA[ rect { fill: #ff0000 } ]]>
</style>
<rect width="16" height="16"/>
<g id="a&amp;b"/>
</svg>"##;
    let pixmap = render(source, 16, 16).unwrap();
    assert_pixel(&pixmap, 8, 8, RED);
}

#[test]
fn bad_documents_are_rejected() {
    assert!(render("<html/>", 16, 16).is_err());
    assert!(render("<svg xmlns=\"http://www.w3.org/2000/svg\"/>", 16, 16).is_err());
    assert!(render("<svg width=\"4\" height=\"4\">", 16, 16).is_err());
    assert!(render(&svg(""), 0, 16).is_err());
    assert!(render(&svg(""), 16, 100_000).is_err());
}

#[test]
fn reference_cycles_terminate() {
    let pixmap = draw(
        r##"<g id="a">
<use href="#a"/>
</g>
<use href="#a"/>
<rect width="2" height="2" fill="red"/>"##,
    );
    assert_pixel(&pixmap, 1, 1, RED);
}
