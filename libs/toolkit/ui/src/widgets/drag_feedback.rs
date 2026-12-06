use crate::{Brush, Rect, text::Style, widgets::ItemPreview};

/// Paint a drag icon with a stack and item count when the selection has multiple items.
///
/// ```ignore
/// use stilra_ui::{IconKind, widgets::{ItemPreview, drag_icon}};
/// drag_icon(brush, ItemPreview::Icon(IconKind::File, false), 3, "Copy");
/// ```
pub fn drag_icon(brush: &mut Brush, preview: ItemPreview<'_>, count: usize, action: &str) {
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

    let artwork = match preview {
        ItemPreview::Image((width, height), _) if width > 0 && height > 0 => {
            let longest = width.max(height) as f32;
            front.place(
                (32.0 * width as f32 / longest).round().max(1.0) as i32,
                (32.0 * height as f32 / longest).round().max(1.0) as i32,
                0.5,
                0.5,
            )
        }
        _ => front,
    };

    preview.paint(brush, artwork, 4, 32);

    if count > 1 {
        let badge = Rect::new(32, 29, 34, 20);
        brush.painter.fill(badge, 10, brush.theme.accent);
        brush.caption(
            &count.to_string(),
            Style::new(12, 700),
            badge,
            brush.theme.ink,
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
