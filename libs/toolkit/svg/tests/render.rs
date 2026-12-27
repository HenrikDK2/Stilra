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

#[test]
fn element_opacity_is_applied_once_to_fill_and_stroke() {
    let map = draw(
        r#"<rect x="2" y="2" width="12" height="12" fill="red" stroke="red" stroke-width="4" opacity=".5"/>"#,
    );
    for x in [1, 2, 8] {
        assert_pixel(&map, x, 8, [255, 0, 0, 128]);
    }
}

#[test]
fn clip_reference_composes_transforms_and_offsets() {
    let map = draw(
        r##"<defs><rect id="r" transform="translate(1 1)" width="2" height="2"/><clipPath id="c"><use href="#r" x="2" y="4" transform="translate(2 0)"/></clipPath></defs><rect width="16" height="16" fill="red" clip-path="url(#c)"/>"##,
    );
    assert_pixel(&map, 5, 5, RED);
    assert_pixel(&map, 4, 5, [0; 4]);
}

#[test]
fn cyclic_clip_reference_stops_before_siblings() {
    let map = draw(
        r##"<defs><use id="loop" href="#loop"/><clipPath id="c"><use href="#loop"/><rect width="2" height="2"/></clipPath></defs><rect width="16" height="16" fill="red" clip-path="url(#c)"/>"##,
    );
    assert_pixel(&map, 1, 1, RED);
    assert_pixel(&map, 7, 7, [0; 4]);
}

#[test]
fn root_effects_match_one_composited_group() {
    let shapes = "<defs><clipPath id='c'><rect width='5' height='16'/></clipPath></defs><rect width='12' height='16'/><rect x='4' width='12' height='16'/>";
    for attr in ["opacity='.5'", "display='none'", "clip-path='url(#c)'"] {
        let root = render(
            &format!("<svg width='16' height='16' {attr}>{shapes}</svg>"),
            16,
            16,
        )
        .unwrap();
        let group = draw(&format!("<g {attr}>{shapes}</g>"));
        assert_eq!(root.pixels, group.pixels, "{attr}");
    }
}

#[test]
fn clip_union_integrates_seams_and_overlaps_once() {
    let clipped = |shapes: &str| {
        draw(&format!(
            "<clipPath id='c'>{shapes}</clipPath><rect width='16' height='16' clip-path='url(#c)'/>"
        ))
        .pixels
    };
    let whole = clipped("<rect x='.25' width='12' height='10'/>");
    for x in ["5.5", "5.25"] {
        assert_eq!(
            whole,
            clipped(&format!(
                "<rect x='.25' width='5.25' height='10'/><path d='M{x} 0V10H12.25V0Z'/>"
            ))
        );
    }

    let half = "<rect width='5.5' height='10'/>";
    assert_eq!(clipped(half), clipped(&half.repeat(2)));
}

#[test]
fn specificity_and_importance_apply_to_shapes_and_stops() {
    for (rule, inline, color) in [
        ("rect.ink,stop.ink", "", RED),
        (".ink", "fill:blue;stop-color:blue", [0, 0, 255, 255]),
        (".ink", "", RED),
    ] {
        let sheet = format!(
            "<style>{rule}{{fill:red;stop-color:red}}rect,stop{{fill:black;stop-color:black}}</style>"
        );
        let source = format!(
            "{sheet}<rect class='ink' style='{inline}' width='8' height='8'/><linearGradient id='g'><stop class='ink' style='{inline}'/></linearGradient><rect y='8' width='8' height='8' style='fill:url(#g)'/>"
        );
        let image = draw(&source);
        assert_pixel(&image, 3, 3, color);
        assert_pixel(&image, 3, 11, color);
    }

    let image = draw(
        "<style>.ink{fill:red !important;stop-color:red !important}</style><rect class='ink' width='8' height='8' style='fill:blue'/><linearGradient id='g'><stop class='ink' style='stop-color:blue'/></linearGradient><rect y='8' width='8' height='8' fill='url(#g)'/>",
    );
    assert_pixel(&image, 3, 3, RED);
    assert_pixel(&image, 3, 11, RED);
}

#[test]
fn square_cap_extends_along_the_tangent() {
    for (line, x, y) in [("M4 8H12", 2, 6), ("M6 6L10 10", 3, 5)] {
        let alpha = |cap| {
            pixel(
                &draw(&format!(
                    "<path d='{line}' stroke='red' stroke-width='4' stroke-linecap='{cap}'/>"
                )),
                x,
                y,
            )[3]
        };
        assert_eq!(alpha("butt"), 0);
        assert!(alpha("square") > alpha("round"));
    }
}

#[test]
fn stretched_strokes_match_transformed_outlines() {
    for (line, rect) in [("M2 5H7", "M2 4H7V6H2Z"), ("M4 2V7", "M3 2H5V7H3Z")] {
        for transform in ["scale(2 1)", "rotate(90 8 8)"] {
            let path =
                |d, style| draw(&format!("<path d='{d}' transform='{transform}' {style}/>")).pixels;
            assert_eq!(
                path(line, "stroke='red' stroke-width='2' fill='none'"),
                path(rect, "fill='red'")
            );
        }
    }
}
#[test]
fn gradients_use_curve_extrema_in_local_space() {
    for (d, height) in [("M0 0Q8 20 16 0Z", 10), ("M0 0C0 16 16 16 16 0Z", 12)] {
        let paint = |units: &str| {
            draw(&format!("<linearGradient id='g' x2='0' {units}><stop stop-color='red'/><stop offset='1' stop-color='blue'/></linearGradient><path d='{d}' transform='translate(0 1)' fill='url(#g)'/>")).pixels
        };
        assert_eq!(
            paint("y2='100%'"),
            paint(&format!("gradientUnits='userSpaceOnUse' y2='{height}'"))
        );
    }
}
