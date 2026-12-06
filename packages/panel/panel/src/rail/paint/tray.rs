use super::{Painter, Rect, Style};
use stilra_color::Rgba;
use stilra_tray::{Icon, ItemId, Status, Tray};

const SIZE: i32 = 20;

impl Painter<'_> {
    pub(super) fn tray_icon(
        &mut self,
        tray: Option<&Tray>,
        (icons, text): (&mut stilra_icons::Icons, &mut stilra_ui::Text),
        id: ItemId,
        tile: Rect,
        color: Rgba,
    ) {
        let Some(item) = tray
            .into_iter()
            .flat_map(Tray::items)
            .find(|item| item.handle == id)
        else {
            return;
        };
        let rect = tile.place(SIZE, SIZE, 0.5, 0.5);
        let attention =
            item.status == Status::NeedsAttention && self.sni_icon(icons, &item.attention, rect);

        if !attention && !self.sni_icon(icons, &item.icon, rect) {
            let label = if item.title.is_empty() {
                &item.id
            } else {
                &item.title
            };
            let initial = label
                .chars()
                .next()
                .map_or("•", |letter| &label[..letter.len_utf8()]);
            self.ui.label(text, initial, Style::Workspace, rect, color);
        }

        self.sni_icon(icons, &item.overlay, tile.place(11, 11, 0.9, 0.9));
    }

    fn sni_icon(&mut self, icons: &mut stilra_icons::Icons, icon: &Icon, rect: Rect) -> bool {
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
