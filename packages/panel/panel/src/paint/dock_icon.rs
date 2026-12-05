//! Dock app icons: theme raster, built-in symbol or generic glyph.

use super::Painter;
use crate::dock::AppIcon;
use stilra_color::Rgba;
use stilra_icons::Icons;
use stilra_raster::{IconKind, Rect as Clip};
use stilra_ui::Rect;

/// Logical size of an app icon inside its 44 px dock tile.
const DOCK_ICON_SIZE: i32 = 32;
/// Space between a smaller tile's edge and its icon.
const MIN_INSET: i32 = 6;

/// The icon side for `tile`: the design size, shrunk so it never reaches the tile edge.
fn icon_size(tile: Rect) -> i32 {
    let inner = tile.width.min(tile.height) - 2 * MIN_INSET;

    DOCK_ICON_SIZE.min(inner).max(1)
}

impl Painter<'_> {
    /// Theme icon when cached, else the built-in symbol, else a generic glyph.
    pub(super) fn dock_icon(
        &mut self,
        index: usize,
        rect: Rect,
        app: (AppIcon, &str),
        icons: &mut Icons,
        glyph: Rgba,
    ) {
        let (art, app_id) = app;
        let scale = self.scale;
        let icon = icon_size(rect);
        let x = rect.x + (rect.width - icon) / 2;
        let y = rect.y + (rect.height - icon) / 2;

        if let Some(raster) = icons.get(app_id, icon as u32, scale as u32) {
            // The loader scales every icon to the requested side, so it fits the inner square.
            let side = raster.side as usize;
            self.ui
                .canvas
                .draw_premultiplied(&raster.pixels, side, side, x * scale, y * scale);

            return;
        }

        // Built-in art sits in the same inner square as theme icons, on the shared tile.
        let side = (icon * scale) as u32;
        let inner = Clip::new(x * scale, y * scale, side, side);

        if !art.draw(&mut self.ui.canvas, inner) {
            self.icon(index, IconKind::GridLauncher, rect, 20, glyph);
        }
    }
}
