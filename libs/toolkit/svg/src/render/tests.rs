use std::fmt::Write as _;

use crate::{
    document::{self, Document},
    pixmap::Pixmap,
    render::Renderer,
    style::{Style, cascade},
    transform::Matrix,
};

const OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">"#;

/// Hostile crossing path spanning `y = 0..16` with ~2400 active edges so row 0 produces
/// non-zero coverage in `mask.pixels` and row 1 exhausts the shared 2M allowance.
fn crossing_fill_d(ribbons: usize, height: f32) -> String {
    let mut d = String::new();

    for i in 0..ribbons {
        let top_x = i as f32 * (16.0 / ribbons as f32);
        let jitter = ((i * 29) % 101) as f32 * 0.02 - 1.0;
        let bottom_x = (16.0 - top_x + jitter).clamp(0.0, 16.0);
        let _ = write!(
            d,
            "M{top_x:.2} 0L{bottom_x:.2} {height:.0}L{:.2} {height:.0}Z",
            bottom_x + 0.05
        );
    }

    d
}

/// Hostile stroked crossing path spanning `y = 2..16`, preceded by a simple row-0 segment
/// so row 0 always writes non-zero coverage into `mask.pixels` before row 2 exhausts budget.
fn crossing_stroke_d(segments: usize, height: f32) -> String {
    let mut d = String::from("M2 0L2 1");

    for i in 0..segments {
        let top_x = i as f32 * (16.0 / segments as f32);
        let jitter = ((i * 29) % 101) as f32 * 0.02 - 1.0;
        let bottom_x = (16.0 - top_x + jitter).clamp(0.0, 16.0);
        let _ = write!(d, "M{top_x:.2} 2L{bottom_x:.2} {height:.0}");
    }

    d
}

struct RenderTrace {
    pixmap: Pixmap,
    exhausted: bool,
    visits: u32,
    clips: u32,
    pixel_ops: u64,
    mask_has_ink: bool,
}

fn run_renderer(source: &str) -> RenderTrace {
    let root = document::read(source).expect("valid svg");
    let document = Document::new(&root, (16.0, 16.0));
    let (style, _) = cascade(&Style::default(), &root, &document.sheet);
    let mut pixmap = Pixmap::new(16, 16);
    let mut renderer = Renderer::new(&document, 16, 16);
    renderer.children(&root, Matrix::IDENTITY, &style, &mut pixmap);

    RenderTrace {
        pixmap,
        exhausted: renderer.exhausted(),
        visits: renderer.visits,
        clips: renderer.clips,
        pixel_ops: renderer.pixel_ops,
        mask_has_ink: renderer.mask.pixels.iter().any(|&pixel| pixel > 0),
    }
}

#[test]
fn children_loop_stops_immediately_after_exhaustion() {
    let d = crossing_fill_d(1200, 16.0);
    let source = format!(
        r#"{OPEN}<path fill="red" d="{d}"/><rect width="16" height="16" fill="blue"/></svg>"#
    );

    let trace = run_renderer(&source);

    assert!(trace.exhausted);
    // Without the guard in `Renderer::children`, the second sibling is visited (`visits == 2`).
    assert_eq!(trace.visits, 1);
    assert!(trace.pixmap.pixels.iter().all(|&pixel| pixel == 0));
}

#[test]
fn paint_skips_blit_and_stroke_when_fill_exhausts_budget() {
    let d = crossing_fill_d(1200, 16.0);
    let source =
        format!(r#"{OPEN}<path fill="red" stroke="blue" stroke-width="2" d="{d}"/></svg>"#);

    let trace = run_renderer(&source);

    assert!(trace.exhausted);
    assert!(
        trace.mask_has_ink,
        "partial fill row 0 must have ink so removing the post-fill guard paints pixmap"
    );
    // Only the fill's `charge(2)` should run; stroke's `charge(2)` and `target.paint` must be skipped.
    assert_eq!(trace.pixel_ops, 2 * 16 * 16);
    assert!(
        trace.pixmap.pixels.iter().all(|&pixel| pixel == 0),
        "partial fill mask must not be painted after exhaustion"
    );
}

#[test]
fn paint_skips_blit_when_stroke_exhausts_budget() {
    let d = crossing_stroke_d(350, 16.0);
    let source =
        format!(r#"{OPEN}<path fill="none" stroke="red" stroke-width="0.5" d="{d}"/></svg>"#);

    let trace = run_renderer(&source);

    assert!(trace.exhausted);
    assert!(
        trace.mask_has_ink,
        "partial stroke row 0 must have ink so removing the post-stroke guard paints pixmap"
    );
    // Row 0 writes non-zero coverage before row 1 exhausts; without the post-stroke guard,
    // `target.paint` would blit non-zero red pixels into row 0.
    assert!(
        trace.pixmap.pixels.iter().all(|&pixel| pixel == 0),
        "partial stroke mask must not be painted after exhaustion"
    );
}

#[test]
fn layered_skips_clip_when_content_exhausts_budget() {
    let d = crossing_fill_d(1200, 16.0);
    let source = format!(
        r##"{OPEN}<defs><clipPath id="c"><rect width="16" height="16"/></clipPath></defs>
        <g opacity="0.5" clip-path="url(#c)"><path fill="red" d="{d}"/></g></svg>"##
    );

    let trace = run_renderer(&source);

    assert!(trace.exhausted);
    // Without the guard after `self.content` in `layered`, `self.clip` runs (`clips == 1`).
    assert_eq!(trace.clips, 0);
    assert!(trace.pixmap.pixels.iter().all(|&pixel| pixel == 0));
}

#[test]
fn clip_and_layered_abort_without_compositing_after_clip_exhaustion() {
    let d = crossing_fill_d(1200, 16.0);
    let source = format!(
        r##"{OPEN}<defs><clipPath id="c">
        <rect width="16" height="16"/>
        <path d="{d}"/>
        <rect width="8" height="8"/>
        </clipPath></defs>
        <g clip-path="url(#c)"><rect width="16" height="16" fill="red"/></g></svg>"##
    );

    let trace = run_renderer(&source);

    assert!(trace.exhausted);
    // Without the guard after `self.mask.fill` in `clip`, child 3 increments `clips` to 3.
    assert_eq!(trace.clips, 2);
    // Without the guard after `self.clip` in `layered`, child 1's full-coverage mask lets
    // `target.draw_layer` composite red pixels onto `pixmap`.
    assert!(
        trace.pixmap.pixels.iter().all(|&pixel| pixel == 0),
        "layer must not be composited when clip path exhausts budget"
    );
}
