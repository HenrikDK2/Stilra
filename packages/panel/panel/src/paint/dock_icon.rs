//! App tile icons: the theme icon, else the app's initial on a round badge.

use super::Painter;
use crate::text::Style;
use stilra_color::Rgba;
use stilra_icons::Icons;
use stilra_ui::{Rect, Text};

/// Logical size of an app icon inside its 44 px tile.
const DOCK_ICON_SIZE: i32 = 32;
/// Space between a smaller tile's edge and its icon.
const MIN_INSET: i32 = 6;

/// The icon side for `tile`: the design size, shrunk so it never reaches the tile edge.
fn icon_size(tile: Rect) -> i32 {
    let inner = tile.width.min(tile.height) - 2 * MIN_INSET;

    DOCK_ICON_SIZE.min(inner).max(1)
}

impl Painter<'_> {
    /// Draws the icon of rail widget `index` when it is an app tile.
    pub(super) fn app_icon(
        &mut self,
        rail: &crate::widgets::Rail,
        index: usize,
        (icons, text): (&mut Icons, &mut Text),
        glyph: Rgba,
    ) {
        if let Some(app) = rail.app_at(index) {
            let rect = rail.widgets[index].rect;

            self.dock_icon(rect, &app.key, icons, text, glyph);
        }
    }

    /// Theme icon when cached, else the first letter of the app ID on a round badge.
    pub(super) fn dock_icon(
        &mut self,
        rect: Rect,
        app_id: &str,
        icons: &mut Icons,
        text: &mut Text,
        glyph: Rgba,
    ) {
        let scale = self.scale;
        let icon = icon_size(rect);
        let x = rect.x + (rect.width - icon) / 2;
        let y = rect.y + (rect.height - icon) / 2;
        let wanted = scale.physical(icon) as u32;

        if let Some(raster) = icons.get(app_id, wanted, 1) {
            // The loader scales every icon to the requested side, so it fits the inner square.
            let side = raster.side as usize;
            self.ui.canvas.draw_premultiplied(
                &raster.pixels,
                side,
                side,
                scale.physical(x),
                scale.physical(y),
            );

            return;
        }

        let badge = Rect::new(x, y, icon, icon);
        let initial: String = app_id
            .chars()
            .next()
            .map(|letter| letter.to_uppercase().collect())
            .unwrap_or_default();

        self.round(badge, icon / 2, glyph, 1);
        self.ui
            .label(text, &initial, Style::Workspace, badge, glyph);
    }
}
