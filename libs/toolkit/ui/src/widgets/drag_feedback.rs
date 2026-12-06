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

/// Paint an insertion ghost and its optional add badge within the bounds supplied by `InsertGap`.
/// ```ignore
/// stilra_ui::widgets::insert_ghost(brush, bounds, icons, app_id, pixels, true);
/// ```
#[cfg(feature = "icons")]
pub fn insert_ghost(
    brush: &mut Brush,
    bounds: Rect,
    icons: &mut crate::icon::Icons,
    app_id: &str,
    pixels: Option<&stilra_icons::PixelIcon>,
    show_add_badge: bool,
) {
    let scale = brush.painter.scale();
    let side = scale.physical(bounds.width).max(1) as u32;
    let destination = stilra_raster::Rect::new(
        scale.physical(bounds.x),
        scale.physical(bounds.y),
        side,
        side,
    );
    let source_side = scale.physical(32) as u32;

    if let Some(pixels) = pixels {
        let side = source_side as usize;

        pixels.with_raster(source_side, |pixels| {
            brush
                .painter
                .canvas
                .blit_premultiplied(pixels, (side, side), destination);
        });
    } else if !icons.paint_scaled(&mut brush.painter.canvas, app_id, source_side, destination) {
        brush
            .painter
            .file_symbol(IconKind::File, bounds, bounds.width, brush.theme.text2);
    }

    if show_add_badge && bounds.width >= 24 {
        let badge = Rect::new(bounds.right() - 12, bounds.bottom() - 12, 12, 12);
        brush.painter.fill(badge, 6, brush.theme.accent);
        brush
            .painter
            .glyph(0, IconKind::Plus, badge, 10, brush.theme.ink);
    }
}
