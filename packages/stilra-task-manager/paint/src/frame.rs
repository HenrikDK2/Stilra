use super::*;
use stilra_ui::Widgets;

/// Fill the damaged band once and register the entire window for blur.
pub fn frame(
    widgets: &mut Widgets,
    pixels: &mut [u32],
    region: Rect,
    scale: Scale,
    app: &mut App,
) -> Rect {
    let layout = app.layout;
    let _stall = stilra_log::StallGuard::start("task-paint", "frame", 50);
    let color = widgets.window_color(layout.bounds, true);
    pixels.fill(color.premultiplied_argb());
    widgets.draw(pixels, region, scale, |brush| contents(brush, app, &layout))
}

#[cfg(test)]
pub(super) fn draw(brush: &mut Brush, app: &mut App, layout: &Layout) -> Rect {
    brush.window_background(layout.bounds, true);
    contents(brush, app, layout)
}
