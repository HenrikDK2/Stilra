//! Damaged SVG text fails cleanly or renders something: no panic, hang or huge allocation.

use std::fmt::Write as _;
use stilra_svg::render;
use stilra_test::{AllocationProbe, robustness};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

const DOCUMENT: &str = r##"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 32 32">
  <style>.a { fill: #336699; stroke: red }</style>
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#ff0000"/>
      <stop offset="1" stop-color="rgb(0,0,255)" stop-opacity="0.5"/>
    </linearGradient>
  </defs>
  <g transform="translate(2 2) rotate(10) scale(1.5)" opacity="0.8">
    <rect class="a" x="1" y="1" width="10" height="10" rx="2"/>
    <circle cx="20" cy="10" r="5" fill="url(#g)"/>
    <ellipse cx="10" cy="24" rx="6" ry="3" fill="lime"/>
    <path d="M2 28 C 6 20, 12 20, 16 28 S 24 30 28 22 A 4 4 0 0 1 30 26 Z"
          fill="none" stroke="#000"/>
    <polygon points="4,4 8,4 6,8" fill="olive"/>
    <line x1="0" y1="0" x2="30" y2="30" stroke="blue" stroke-width="2"/>
  </g>
</svg>"##;

#[test]
fn renderer_survives_damaged_documents() {
    robustness("svg", &[DOCUMENT.as_bytes()], |bytes| {
        let text = String::from_utf8_lossy(bytes);
        let _ = render(&text, 16, 16);
    });
}

/// Renders on a thread so a regression fails by timeout instead of hanging the suite.
fn render_within(source: String, seconds: u64) -> Option<Result<(), &'static str>> {
    render_at(source, 16, seconds)
}

fn render_at(source: String, size: u32, seconds: u64) -> Option<Result<(), &'static str>> {
    let (sender, receiver) = std::sync::mpsc::channel();

    std::thread::spawn(move || {
        let _ = sender.send(render(&source, size, size).map(|_| ()));
    });

    receiver
        .recv_timeout(std::time::Duration::from_secs(seconds))
        .ok()
}

const OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">"#;

#[test]
fn use_fan_out_is_budgeted() {
    let mut source = format!("{OPEN}<defs><rect id=\"g0\" width=\"4\" height=\"4\"/>");

    for level in 1..=12 {
        let _ = write!(source, r##"<g id="g{level}">"##);
        source.push_str(&format!(r##"<use href="#g{}"/>"##, level - 1).repeat(10));
        source.push_str("</g>");
    }

    source.push_str(r##"</defs><use href="#g12"/></svg>"##);

    assert_eq!(render_within(source, 10), Some(Err("svg too complex")));
}

#[test]
fn opacity_layers_are_budgeted() {
    let mut source = format!("{OPEN}<defs><g id=\"a\" opacity=\"0.5\">");
    source.push_str("<rect width=\"4\" height=\"4\"/></g></defs>");
    source.push_str(&r##"<use href="#a"/>"##.repeat(5000));
    source.push_str("</svg>");

    assert_eq!(render_within(source, 10), Some(Err("svg too complex")));
}

#[test]
fn non_finite_numbers_are_rejected_and_curves_stay_bounded() {
    let mut source = format!("{OPEN}<path fill=\"none\" stroke=\"red\" d=\"");
    source.push_str(&"M0 0C1e999 0 0 1e999 5 5C1e30 0 0 1e30 5 5".repeat(20_000));
    source.push_str(r#""/></svg>"#);

    assert!(render_within(source, 20).is_some());
}

#[test]
fn curve_points_are_budgeted_across_the_document() {
    let mut source = format!("{OPEN}<defs><path id=\"p\" fill=\"none\" stroke=\"red\" d=\"");
    source.push_str(&"M0 0C1e30 0 0 1e30 5 5".repeat(200));
    source.push_str("\"/></defs>");
    source.push_str(&"<use href=\"#p\"/>".repeat(5000));
    source.push_str("</svg>");

    assert_eq!(render_within(source, 20), Some(Err("svg too complex")));
}

#[test]
fn clip_path_children_are_budgeted() {
    let mut source = format!("{OPEN}<defs><clipPath id=\"c\">");
    source.push_str(&"<rect width=\"4\" height=\"4\"/>".repeat(5000));
    source.push_str("</clipPath></defs><g clip-path=\"url(#c)\">");
    source.push_str("<rect width=\"8\" height=\"8\"/></g></svg>");

    assert_eq!(render_within(source, 20), Some(Err("svg too complex")));
}

#[test]
fn line_segments_are_budgeted_across_the_document() {
    let mut source = format!("{OPEN}<defs><path id=\"p\" d=\"M0 0");
    source.push_str(&"l1 1l-1 -1".repeat(50_000));
    source.push_str("\"/></defs>");
    source.push_str(&"<use href=\"#p\"/>".repeat(100));
    source.push_str("</svg>");

    assert_eq!(render_within(source, 20), Some(Err("svg too complex")));
}

#[test]
fn canvas_passes_are_budgeted_across_the_document() {
    let mut source = format!("{OPEN}<defs><rect id=\"r\" width=\"4\" height=\"4\"/></defs>");
    source.push_str(&"<use href=\"#r\"/>".repeat(20_000));
    source.push_str("</svg>");

    assert_eq!(render_at(source, 512, 20), Some(Err("svg too complex")));
}

#[test]
fn many_opacity_groups_below_the_caps_still_render() {
    let mut source = format!("{OPEN}<defs><g id=\"a\" opacity=\"0.5\">");
    source.push_str("<rect width=\"4\" height=\"4\"/></g></defs>");
    source.push_str(&"<use href=\"#a\"/>".repeat(300));
    source.push_str("</svg>");

    assert_eq!(render_within(source, 20), Some(Ok(())));
}

#[test]
fn gradient_nan_stop_offset_does_not_panic() {
    let source = format!(
        "{OPEN}<defs><linearGradient id=\"g\">\
         <stop offset=\"NaN\" stop-color=\"red\"/>\
         <stop offset=\"1\" stop-color=\"blue\"/>\
         </linearGradient></defs>\
         <rect width=\"16\" height=\"16\" fill=\"url(#g)\"/></svg>"
    );

    assert_eq!(render_within(source, 20), Some(Ok(())));
}

#[test]
fn repeated_ampersands_do_not_stall_entity_decoding() {
    let mut source = format!("{OPEN}<title>");
    source.push_str(&"&".repeat(256 * 1024));
    source.push_str("</title><rect width=\"16\" height=\"16\"/></svg>");

    assert_eq!(render_within(source, 20), Some(Ok(())));
}

#[test]
fn crossing_segments_do_not_hang_rasterizer() {
    // ~40 KB SVG with 3200 mutually crossing straight segments across a single pixel row.
    let mut source = format!("{OPEN}<path fill=\"red\" d=\"");

    for i in 0..1600 {
        let top_x = i as f32 * (16.0 / 1600.0);
        let jitter = ((i * 29) % 101) as f32 * 0.02 - 1.0;
        let bottom_x = (16.0 - top_x + jitter).clamp(0.0, 16.0);
        let _ = write!(
            source,
            "M{top_x:.2} 0L{bottom_x:.2} 1L{:.2} 1Z",
            bottom_x + 0.05
        );
    }

    source.push_str("\"/></svg>");
    assert!(source.len() < 50 * 1024, "payload size {}", source.len());

    let start = std::time::Instant::now();
    let result = render(&source, 16, 16);
    let elapsed = start.elapsed();

    assert_eq!(result.err(), Some("svg too complex"));
    assert!(
        elapsed < std::time::Duration::from_millis(100),
        "hostile crossing SVG took {elapsed:?}, expected <100ms"
    );
}

#[test]
fn crossing_stroked_segments_do_not_hang_rasterizer() {
    let mut source = format!("{OPEN}<path fill=\"none\" stroke=\"red\" stroke-width=\"0.5\" d=\"");

    for i in 0..1200 {
        let top_x = i as f32 * (16.0 / 1200.0);
        let jitter = ((i * 29) % 101) as f32 * 0.02 - 1.0;
        let bottom_x = (16.0 - top_x + jitter).clamp(0.0, 16.0);
        let _ = write!(source, "M{top_x:.2} 0L{bottom_x:.2} 1");
    }

    source.push_str("\"/></svg>");

    let start = std::time::Instant::now();
    let result = render(&source, 16, 16);
    let elapsed = start.elapsed();

    assert_eq!(result.err(), Some("svg too complex"));
    assert!(
        elapsed < std::time::Duration::from_millis(100),
        "hostile crossing stroked SVG took {elapsed:?}, expected <100ms"
    );
}

#[test]
fn thirty_two_edge_use_fan_out_is_budgeted() {
    // 16 thin sloped non-crossing ribbons => 32 active edges per row, repeated via `<use>`.
    let mut source = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="4096" viewBox="0 0 16 4096"><defs><path id="p" fill="red" d=""#,
    );

    for i in 0..16 {
        let x = i as f32 + 0.1;
        let _ = write!(
            source,
            "M{x:.1} 0L{:.1} 4096L{:.1} 4096L{:.1} 0Z",
            x + 0.3,
            x + 0.6,
            x + 0.4
        );
    }

    source.push_str(r#""/></defs>"#);
    source.push_str(&r##"<use href="#p"/>"##.repeat(1000));
    source.push_str("</svg>");

    let start = std::time::Instant::now();
    let result = render(&source, 16, 4096);
    let elapsed = start.elapsed();

    assert_eq!(result.err(), Some("svg too complex"));
    assert!(
        elapsed < std::time::Duration::from_millis(250),
        "32-edge <use> fan-out at 16x4096 took {elapsed:?}, expected <250ms"
    );
}

#[test]
fn wide_multi_substrip_use_fan_out_is_budgeted() {
    // Wide 4096x1 strip with 4 active edges across 2000 vertex sub-strips, repeated via `<use>`.
    let mut source = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="4096" height="1" viewBox="0 0 4096 1"><defs><path id="p" fill="red" d="M0 0L4096 1L4095 1L1 0Z"#,
    );

    for i in 1..=2000 {
        let y = i as f32 / 2001.0;
        let _ = write!(
            source,
            "M10 {y:.5}L11 {:.5}L10 {:.5}Z",
            y + 0.0002,
            y + 0.0002
        );
    }

    source.push_str(r#""/></defs>"#);
    source.push_str(&r##"<use href="#p"/>"##.repeat(100));
    source.push_str("</svg>");

    let start = std::time::Instant::now();
    let result = render(&source, 4096, 1);
    let elapsed = start.elapsed();

    assert_eq!(result.err(), Some("svg too complex"));
    assert!(
        elapsed < std::time::Duration::from_millis(250),
        "4096x1 multi-substrip <use> fan-out took {elapsed:?}, expected <250ms"
    );
}

#[test]
fn crossing_clip_path_and_multi_element_abort_cleanly() {
    let mut source = format!("{OPEN}<defs><clipPath id=\"c\"><path d=\"");

    for i in 0..1600 {
        let top_x = i as f32 * (16.0 / 1600.0);
        let jitter = ((i * 29) % 101) as f32 * 0.02 - 1.0;
        let bottom_x = (16.0 - top_x + jitter).clamp(0.0, 16.0);
        let _ = write!(
            source,
            "M{top_x:.2} 0L{bottom_x:.2} 1L{:.2} 1Z",
            bottom_x + 0.05
        );
    }

    source.push_str(
        r##""/><rect width="16" height="16"/></clipPath></defs><g clip-path="url(#c)"><rect width="16" height="16" fill="red"/></g><rect width="16" height="16" fill="blue"/></svg>"##,
    );

    let start = std::time::Instant::now();
    let result = render(&source, 16, 16);
    let elapsed = start.elapsed();

    assert_eq!(result.err(), Some("svg too complex"));
    assert!(
        elapsed < std::time::Duration::from_millis(100),
        "hostile crossing clipPath SVG took {elapsed:?}, expected <100ms"
    );
}

#[test]
fn deep_nested_layers_at_max_canvas_hit_memory_budget() {
    let mut source = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16">"#,
    );
    for _ in 0..24 {
        source.push_str(r#"<g opacity="0.5">"#);
    }
    source.push_str(r#"<rect width="16" height="16" fill="red"/>"#);
    for _ in 0..24 {
        source.push_str("</g>");
    }
    source.push_str("</svg>");

    let result = render(&source, 4096, 4096);
    assert_eq!(result.err(), Some("svg too complex"));
}
