use panel_dashboard::TextStyle as Style;
use panel_rail_tray::widgets::{Colors, status::GLYPH};
use stilra_tray::{Icon, ItemId, Status, Tray};
use stilra_ui::widgets::Badge;
use stilra_ui::{Painter, Rect};

/// Optical inset for full-bleed raster/app tray icons inside a `GLYPH` slot so their
/// visual weight matches symbolic status glyphs, which carry built-in padding.
const FULL_BLEED_INSET: i32 = 2;

/// The caches a tray icon draws its image or initial from.
pub(crate) struct TrayArt<'a> {
    pub icons: &'a mut stilra_icons_themes::Icons,
    pub text: &'a mut stilra_ui::Text,
}

pub(crate) fn tray_icon(
    painter: &mut Painter,
    tray: Option<&Tray>,
    art: TrayArt<'_>,
    id: ItemId,
    tile: Rect,
    colors: &Colors,
) {
    let TrayArt { icons, text } = art;
    let Some(item) = tray
        .into_iter()
        .flat_map(Tray::items)
        .find(|item| item.handle == id)
    else {
        return;
    };
    let rect = tile.place(GLYPH, GLYPH, 0.5, 0.5);
    let full_bleed = rect.inset(FULL_BLEED_INSET);
    let slots = (rect, full_bleed);
    let attention = item.status == Status::NeedsAttention;
    let shown = attention && sni_icon(painter, icons, &item.attention, slots, colors.icon);

    if !shown
        && !sni_icon(painter, icons, &item.icon, slots, colors.icon)
        && !painter.app_icon(icons, &item.id, full_bleed, full_bleed.width)
    {
        let label = if item.title.is_empty() {
            &item.id
        } else {
            &item.title
        };
        let initial = label
            .chars()
            .next()
            .map_or("•", |letter| &label[..letter.len_utf8()]);
        painter.label(text, initial, Style::Title, rect, colors.icon);
    }

    let overlay = tile.place(11, 11, 0.9, 0.9);
    sni_icon(
        painter,
        icons,
        &item.overlay,
        (overlay, overlay),
        colors.icon,
    );

    if attention {
        Badge::attention(painter, tile, colors.detail);
    }
}

fn sni_icon(
    painter: &mut Painter,
    icons: &mut stilra_icons_themes::Icons,
    icon: &Icon,
    (symbolic, full_bleed): (Rect, Rect),
    ink: stilra_color::Rgba,
) -> bool {
    if icon
        .symbolic_names()
        .any(|name| painter.symbolic_icon(icons, name, symbolic, ink))
    {
        return true;
    }

    for name in icon.names() {
        if painter.app_icon(icons, name, full_bleed, full_bleed.width) {
            return true;
        }
    }

    let side = painter.scale().physical(full_bleed.width) as usize;
    let pixmap = icon.pixmaps.iter().min_by_key(|pixmap| {
        let (width, height) = pixmap.size();
        let extent = width.max(height);
        (extent < side, extent.abs_diff(side))
    });

    if let Some(pixmap) = pixmap {
        painter.pixel_icon(pixmap, full_bleed);
    }

    pixmap.is_some()
}
