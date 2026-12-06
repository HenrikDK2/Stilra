use crate::{Brush, Rect, Rgba, text::Style, widgets::ItemPreview};

/// Paint a drag icon with a stack and item count when the selection has multiple items.
///
/// ```ignore
/// use stilra_ui::{IconKind, widgets::{ItemPreview, drag_icon}};
/// drag_icon(brush, ItemPreview::Icon(IconKind::File, false), 3, "Copy");
/// ```
pub fn drag_icon(brush: &mut Brush, preview: ItemPreview<'_>, count: usize, action: &str) {
    let front = Rect::new(0, 0, 44, 44);
    let stacked = count > 1;
    let back = front.offset(4, 4);
    let base = Rgba {
        alpha: 255,
        ..brush.theme.popover
    };

    let card = Rgba {
        alpha: 255,
        ..base.lerp(brush.theme.text1, 0.13)
    };

    let shadow = Rgba {
        alpha: brush.theme.shadow.alpha / 3,
        ..brush.theme.shadow
    };

    let footprint = if stacked { back } else { front };

    for (x, y) in [(2, 3), (1, 2)] {
        brush.painter.fill(footprint.offset(x, y), 8, shadow);
    }

    if stacked {
        let backing = Rgba {
            alpha: 255,
            ..base.lerp(brush.theme.text1, 0.08)
        };

        brush.painter.fill(back, 8, backing);
    }

    brush.painter.fill(front, 8, card);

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

    if stacked {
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
        brush.painter.fill(hint, 8, card);
        brush.caption(action, Style::new(12, 400), hint, brush.theme.text1);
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
