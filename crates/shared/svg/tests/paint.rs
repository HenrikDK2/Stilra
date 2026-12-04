//! Gradients, groups, opacity layers, CSS, references and clipping.

mod common;

use common::*;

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
