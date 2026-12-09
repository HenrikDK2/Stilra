use super::layout::{Fill, Layout};
use crate::pattern::Canvas;

/// Text gray: below the near-white bars, so it never reads as part of the test.
const INK: u8 = 200;

/// Paints the whole card; the three header lines are text only, the rest is the test.
///
/// The surface is untagged and sized in physical pixels (`size` is the buffer the
/// compositor shows 1:1 through the viewport, also at fractional output scales), so
/// one-pixel rows reach the panel unfiltered.
pub fn paint(canvas: &mut Canvas, layout: &Layout, header: [&str; 3], footer: &str) {
    let (width, height) = (canvas.width, canvas.height);

    canvas.fill(0, 0, width, height, 0);

    for region in &layout.regions {
        let rect = region.rect;

        match region.fill {
            Fill::Solid(color) => canvas.fill(rect.x, rect.y, rect.width, rect.height, color),
            Fill::Lines { period } => {
                for row in (0..rect.height).step_by(period) {
                    canvas.fill(rect.x, rect.y + row, rect.width, 1, 0xff_ffff);
                }
            }
        }
    }

    for label in &layout.labels {
        canvas.text_at(&label.text, label.x, label.y, label.scale, INK);
    }

    let gamma = layout
        .regions
        .iter()
        .find(|region| region.name.starts_with("lines"))
        .map_or(0, |region| region.rect.x);
    let scale = layout.text_scale;
    let row = layout
        .regions
        .iter()
        .filter(|region| region.name.starts_with("lines"));

    for (region, name) in row.zip(super::layout::LEVELS.iter().map(|level| level.name)) {
        let x = gamma.saturating_sub((name.len() * 6 + 2) * scale);

        canvas.text_at(
            name,
            x.max(2),
            region.rect.y + region.rect.height / 3,
            scale,
            INK,
        );
    }

    let head = (width / 600).clamp(1, 3);

    for (line, text) in header.iter().enumerate() {
        canvas.text(text, height * (3 + 5 * line) / 100, head, INK);
    }

    canvas.text(footer, height * 93 / 100, head, INK);
}
