use super::{Painter, Rect, Style};
use crate::widgets::{Colors, status::GLYPH};
use stilra_tray::{Icon, ItemId, Status, Tray};
use stilra_ui::widgets::Badge;

/// Optical inset for full-bleed raster/app tray icons inside a `GLYPH` slot so their
/// visual weight matches symbolic status glyphs, which carry built-in padding.
const FULL_BLEED_INSET: i32 = 2;

impl Painter<'_> {
    pub(super) fn tray_icon(
        &mut self,
        tray: Option<&Tray>,
        (icons, text): (&mut stilra_icons::Icons, &mut stilra_ui::Text),
        id: ItemId,
        tile: Rect,
        colors: &Colors,
    ) {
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
        let shown = attention && self.sni_icon(icons, &item.attention, slots, colors.icon);

        if !shown
            && !self.sni_icon(icons, &item.icon, slots, colors.icon)
            && !self
                .ui
                .app_icon(icons, &item.id, full_bleed, full_bleed.width)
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
            self.ui
                .label(text, initial, Style::Title, rect, colors.icon);
        }

        let overlay = tile.place(11, 11, 0.9, 0.9);
        self.sni_icon(icons, &item.overlay, (overlay, overlay), colors.icon);

        if attention {
            Badge::attention(&mut self.ui, tile, colors.detail);
        }
    }

    fn sni_icon(
        &mut self,
        icons: &mut stilra_icons::Icons,
        icon: &Icon,
        (symbolic, full_bleed): (Rect, Rect),
        ink: stilra_color::Rgba,
    ) -> bool {
        if icon
            .symbolic_names()
            .any(|name| self.ui.symbolic_icon(icons, name, symbolic, ink))
        {
            return true;
        }

        for name in icon.names() {
            if self.ui.app_icon(icons, name, full_bleed, full_bleed.width) {
                return true;
            }
        }

        let side = self.scale.physical(full_bleed.width) as usize;
        let pixmap = icon.pixmaps.iter().min_by_key(|pixmap| {
            let (width, height) = pixmap.size();
            let extent = width.max(height);
            (extent < side, extent.abs_diff(side))
        });

        if let Some(pixmap) = pixmap {
            self.ui.pixel_icon(pixmap, full_bleed);
        }

        pixmap.is_some()
    }
}
