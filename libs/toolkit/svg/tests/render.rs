//! Whole-document behavior: sizing, defaults, errors and skipped content.

mod common;

use common::*;
use stilra_svg::render;

#[test]
fn rounded_rectangle_clips_corners() {
    let pixmap = draw("<rect width=\"16\" height=\"16\" rx=\"8\" ry=\"8\" fill=\"lime\"/>");
    assert_pixel(&pixmap, 8, 8, GREEN);
    assert_pixel(&pixmap, 0, 0, CLEAR);
    assert_pixel(&pixmap, 15, 15, CLEAR);
}

#[test]
fn non_square_output_centers_the_drawing() {
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
<rect width="8" height="8" fill="blue"/>
</svg>"##;
    let pixmap = render(source, 32, 16).unwrap();
    assert_pixel(&pixmap, 16, 8, BLUE);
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
    assert!(render("", 16, 16).is_err());
    assert!(render("<html/>", 16, 16).is_err());
    assert!(render("<svg xmlns=\"http://www.w3.org/2000/svg\"/>", 16, 16).is_err());
    assert!(render("<svg width=\"4\" height=\"4\">", 16, 16).is_err());
    assert!(render(&svg(""), 0, 16).is_err());
    assert!(render(&svg(""), 16, 100_000).is_err());
    assert!(render(&svg(""), u32::MAX, u32::MAX).is_err());
    let oversize = " ".repeat((8 << 20) + 1);
    assert_eq!(render(&oversize, 1, 1).err(), Some("svg too large"));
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
