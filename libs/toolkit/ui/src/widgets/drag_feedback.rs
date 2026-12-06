use crate::{Brush, IconKind, Rect, text::Style};

/// Paint a drag icon with a stack and item count when the selection has multiple items.
///
/// ```ignore
/// stilra_ui::widgets::drag_icon(brush, stilra_ui::IconKind::File, 3, "Copy");
/// ```
pub fn drag_icon(brush: &mut Brush, icon: IconKind, count: usize, action: &str) {
    let front = Rect::new(0, 0, 44, 44);

    if count > 1 {
        brush.frame(
            Rect::new(6, 6, 44, 44),
            8,
            brush.theme.card,
            Some(brush.theme.focus),
        );
    }

    brush.frame(front, 8, brush.theme.card, Some(brush.theme.focus));
    brush
        .painter
        .file_symbol(icon, front, 32, brush.theme.accent_text);

    if count > 1 {
        let badge = Rect::new(32, 29, 34, 20);
        brush.painter.fill(badge, 10, brush.theme.soft);
        brush.caption(
            &count.to_string(),
            Style::new(12, 700),
            badge,
            brush.theme.accent_text,
        );
    }

    if !action.is_empty() {
        let hint = Rect::new(0, 51, 74, 22);
        brush.frame(hint, 8, brush.theme.card, Some(brush.theme.focus));
        brush.caption(action, Style::new(12, 600), hint, brush.theme.text1);
    }
}

/// Draw the outline of an accepting drop target above its contents.
///
/// ```ignore
/// stilra_ui::widgets::drop_highlight(brush, row);
/// ```
pub fn drop_highlight(brush: &mut Brush, area: Rect) {
    let bounds = area.inset(2);

    if !bounds.is_empty() && bounds.intersects(brush.painter.clip()) {
        brush.painter.ring(bounds, 6, 2, brush.theme.focus);
    }
}
