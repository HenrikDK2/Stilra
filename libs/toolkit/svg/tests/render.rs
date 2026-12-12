//! Whole-document behavior: sizing, defaults, errors and skipped content.

mod common;

use common::*;
use stilra_svg::render;

#[test]
fn malformed_path_data_keeps_the_valid_prefix() {
    let pixmap = draw("<path fill=\"red\" d=\"M0 0 H8 V8 H0 z M 10 x\"/>");
    assert_pixel(&pixmap, 4, 4, RED);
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

#[test]
fn gradient_stops_resolve_their_own_theme_colors() {
    let pixmap = draw(
        r##"<style>
        .ink { color: #204060; }
        .accent { stop-color: #ff0000; stop-opacity: .5; }
        </style>
        <defs color="#0080ff">
          <linearGradient id="theme">
            <stop class="ink" style="stop-color:currentColor"/>
          </linearGradient>
          <radialGradient id="linked" xlink:href="#theme"/>
          <linearGradient id="inherited"><stop stop-color="currentColor"/></linearGradient>
          <linearGradient id="overridden">
            <stop stop-color="blue" class="accent" style="stop-color:#00ff00"/>
          </linearGradient>
          <linearGradient id="styled"><stop class="accent" stop-color="blue"/></linearGradient>
        </defs>
        <g color="yellow">
          <rect width="8" height="8" fill="url(#linked)"/>
          <rect x="8" width="8" height="8" fill="url(#inherited)"/>
          <rect y="8" width="8" height="8" fill="url(#overridden)"/>
          <rect x="8" y="8" width="8" height="8" fill="url(#styled)"/>
        </g>"##,
    );
    assert_pixel(&pixmap, 4, 4, [32, 64, 96, 255]);
    assert_pixel(&pixmap, 12, 4, [0, 128, 255, 255]);
    assert_pixel(&pixmap, 4, 12, [0, 255, 0, 128]);
    assert_pixel(&pixmap, 12, 12, [255, 0, 0, 128]);
}
