use crate::{
    Brush, Rect, Rgba,
    text::Style,
    widgets::{Badge, ItemPreview},
};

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
        ItemPreview::Image((width, height), _) | ItemPreview::Film((width, height), _)
            if width > 0 && height > 0 =>
        {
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
        Badge::new(badge, &count.to_string())
            .tint(brush.theme.accent, brush.theme.ink)
            .style(Style::new(12, 700))
            .caption()
            .paint(brush);
    }

    if !action.is_empty() {
        let hint = Rect::new(0, 51, 74, 22);
        Badge::new(hint, action)
            .tint(card, brush.theme.text1)
            .style(Style::new(12, 400))
            .radius(8)
            .caption()
            .paint(brush);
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

/// Paint a selection rectangle inside its viewport.
/// ```ignore
/// stilra_ui::widgets::selection_marquee(brush, bounds);
/// ```
pub fn selection_marquee(brush: &mut Brush, area: Rect) {
    brush.tint(area, 0, brush.theme.accent, 0.18);
    brush.painter.ring(area, 0, 1, brush.theme.focus);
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
    pixels: Option<&stilra_icons_pixels::PixelIcon>,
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
        brush.painter.file_symbol(
            crate::IconKind::File,
            bounds,
            bounds.width,
            brush.theme.text2,
        );
    }

    if show_add_badge && bounds.width >= 24 {
        let badge = Rect::new(bounds.right() - 12, bounds.bottom() - 12, 12, 12);
        brush.painter.fill(badge, 6, brush.theme.accent);
        brush
            .painter
            .glyph(0, crate::IconKind::Plus, badge, 10, brush.theme.ink);
    }
}
