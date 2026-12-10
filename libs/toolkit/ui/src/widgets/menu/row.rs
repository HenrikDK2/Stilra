//! A plain popup row: highlight, label and submenu arrow.

use super::{Brush, MenuItem};
use crate::{IconKind, Rect, interact::State, text::Style};

pub(super) fn paint_popup_row(
    brush: &mut Brush,
    mut label_area: Rect,
    label: &str,
    (item, first): (MenuItem<'_>, bool),
    state: State,
    tint: f32,
) {
    let ink = if state.disabled {
        brush.theme.text3
    } else if tint > 0.0 || state.focus {
        // Keep controls visible over the selected row.
        brush.tint(
            label_area.inset(1),
            7,
            brush.theme.accent,
            if state.focus { 1.0 } else { tint },
        );
        brush.theme.ink
    } else {
        brush.theme.text1
    };

    if matches!(item, MenuItem::Submenu(_)) {
        let arrow = label_area.place(26, label_area.height, 1., 0.5);
        brush
            .painter
            .glyph(0, IconKind::ChevronRight, arrow, 16, ink);
        label_area.width -= arrow.width;
    }

    let style = Style::new(13, if first { 650 } else { 500 });
    brush.label_left(label, style, label_area.inset(8), ink);
}
