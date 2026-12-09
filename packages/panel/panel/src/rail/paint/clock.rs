//! Rail clock: digit ink centred between the separator and the rail bottom.

use super::{Brush, Rect, Style};
use crate::widgets::Colors;

pub fn paint_clock(
    brush: &mut Brush<'_, '_>,
    compact: bool,
    rect: Rect,
    hour: &str,
    minute: &str,
    colors: &Colors,
) {
    use crate::widgets::status::{CLOCK_BOTTOM, CLOCK_GAP, clock_ink_tops, separator_rise};

    // The minute reading provides at most two ASCII digits per field.
    let mut time = [b':'; 5];
    time[..hour.len()].copy_from_slice(hour.as_bytes());
    time[hour.len() + 1..hour.len() + 3].copy_from_slice(minute.as_bytes());
    let joined = std::str::from_utf8(&time[..hour.len() + 3]).unwrap_or_default();
    let scale = brush.painter.scale();
    // Below the separator line down to the rail edge.
    let top = rect.y - separator_rise(compact) + 1;
    let (slot_top, slot) = scale.physical_span(top, rect.bottom() + CLOCK_BOTTOM - top);

    let (style, height, gap) = if compact {
        (Style::CompactTime, rect.height, 0)
    } else {
        (Style::Time, 20, scale.physical(CLOCK_GAP))
    };
    // Ink of a reference digit places the lines, so the clock never shifts with the time.
    let Some(ink) = brush
        .text
        .label("1", style, height, scale)
        .map(|label| label.ink_bounds())
    else {
        return;
    };

    let lines: &[(&str, _)] = if compact {
        &[(joined, colors.text)]
    } else {
        &[(hour, colors.text), (minute, colors.detail)]
    };
    let tops = clock_ink_tops(slot, ink.height, gap, lines.len() as i32);
    let (x, width) = scale.physical_span(rect.x, rect.width);

    for (&(value, color), top) in lines.iter().zip(tops) {
        if let Some(label) = brush.text.label(value, style, height, scale) {
            let left = x + (width - label.width()) / 2;
            label.draw_at_mask(
                &mut brush.painter.canvas,
                (left, slot_top + top - ink.y),
                color,
            );
        }
    }
}
