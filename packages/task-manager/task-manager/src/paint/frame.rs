use super::*;
use stilra_ui::Widgets;

fn backdrop(brush: &mut Brush, area: Rect) {
    // Keep dense table readings legible over a frosted window.
    brush.popover(area, 0, false);
    brush.frame(area, 0, alpha(brush.theme.popover, 128), None);
}

/// The window backdrop is uniform. Resolve it once with the current frost
/// setting instead of blending two full layers for every moving pixel.
pub(crate) fn frame(
    widgets: &mut Widgets,
    pixels: &mut [u32],
    region: Rect,
    scale: Scale,
    app: &mut App,
) -> Rect {
    let layout = app.layout;
    // Clip the paint to one pixel but register the full glass silhouette.
    let point = Rect::new(0, 0, 1, 1);
    let mut color = [0];
    widgets.draw(&mut color, point, Scale::ONE, |brush| {
        backdrop(brush, layout.bounds)
    });
    pixels.fill(color[0]);
    widgets.draw(pixels, region, scale, |brush| contents(brush, app, &layout))
}

#[cfg(test)]
pub(super) fn draw(brush: &mut Brush, app: &mut App, layout: &Layout) -> Rect {
    backdrop(brush, layout.bounds);
    contents(brush, app, layout)
}
