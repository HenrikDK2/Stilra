use super::{Painter, Rect, Style};
use crate::widgets::{Colors, status::GLYPH};
use stilra_ui::widgets::Badge;
use stilra_tray::{Icon, ItemId, Status, Tray};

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
        let attention = item.status == Status::NeedsAttention;
        let shown = attention && self.sni_icon(icons, &item.attention, rect, colors.icon);

        if !shown
            && !self.sni_icon(icons, &item.icon, rect, colors.icon)
            && !self.ui.app_icon(icons, &item.id, rect, rect.width)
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

        self.sni_icon(
            icons,
            &item.overlay,
            tile.place(11, 11, 0.9, 0.9),
            colors.icon,
        );

        if attention {
            Badge::attention(&mut self.ui, tile, colors.detail);
        }
    }

    fn sni_icon(
        &mut self,
        icons: &mut stilra_icons::Icons,
        icon: &Icon,
        rect: Rect,
        ink: stilra_color::Rgba,
    ) -> bool {
        if icon
            .symbolic_names()
            .any(|name| self.ui.symbolic_icon(icons, name, rect, ink))
        {
            return true;
        }

        for name in icon.names() {
            if self.ui.app_icon(icons, name, rect, rect.width) {
                return true;
            }
        }

        let side = self.scale.physical(rect.width) as usize;
        let pixmap = icon.pixmaps.iter().min_by_key(|pixmap| {
            let (width, height) = pixmap.size();
            let extent = width.max(height);
            (extent < side, extent.abs_diff(side))
        });

        if let Some(pixmap) = pixmap {
            self.ui.pixel_icon(pixmap, rect);
        }

        pixmap.is_some()
    }
}
