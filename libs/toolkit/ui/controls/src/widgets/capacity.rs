use crate::Rect;

use super::Brush;

/// Paint a capacity meter. A missing measurement shows the track alone.
///
/// ```
/// # use stilra_ui_controls::{Brush, Rect, widgets::capacity_bar};
/// # fn draw(brush: &mut Brush) {
/// capacity_bar(brush, Rect::new(0, 0, 120, 4), Some((30, 100)));
/// # }
/// ```
pub fn capacity_bar(brush: &mut Brush, area: Rect, available_and_total: Option<(u64, u64)>) {
    brush.painter.fill(area, 2, brush.theme.track);

    if let Some((available, total)) = available_and_total.filter(|&(_, total)| total != 0) {
        let fraction = 1.0 - (available.min(total) as f64 / total as f64);
        let width = (f64::from(area.width) * fraction).round() as i32;

        let color = if fraction >= 0.9 {
            brush.theme.danger
        } else {
            brush.theme.accent
        };
        brush.painter.fill(Rect { width, ..area }, 2, color);
    }
}

/// Paint the empty outline used when a resource has no capacity to measure.
pub fn capacity_outline(brush: &mut Brush, bar: Rect) {
    let ink = brush.theme.track;

    for y in [bar.y, bar.bottom() - 1] {
        brush
            .painter
            .fill(Rect::new(bar.x, y, bar.width, 1), 0, ink);
    }

    for x in [bar.x, bar.right() - 1] {
        brush
            .painter
            .fill(Rect::new(x, bar.y + 1, 1, bar.height - 2), 0, ink);
    }
}
