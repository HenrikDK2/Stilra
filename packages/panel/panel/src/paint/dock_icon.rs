//! Dock app icons: theme raster, built-in symbol or generic glyph.

use super::Painter;
use crate::{dock::AppIcon, widgets::Rect};
use stilra_color::Rgba;
use stilra_icons::Icons;
use stilra_raster::{IconKind, Rect as Clip};

/// Logical size of an app icon inside its 44 px dock tile.
const DOCK_ICON_SIZE: i32 = 32;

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
        let x = rect.x + (rect.w - DOCK_ICON_SIZE) / 2;
        let y = rect.y + (rect.h - DOCK_ICON_SIZE) / 2;

        if let Some(raster) = icons.get(app_id, DOCK_ICON_SIZE as u32, scale as u32) {
            let side = raster.side as usize;
            self.canvas
                .draw_premultiplied(&raster.pixels, side, side, x * scale, y * scale);

            return;
        }

        let tile = Clip::new(
            rect.x * scale,
            rect.y * scale,
            (rect.w * scale) as u32,
            (rect.h * scale) as u32,
        );

        if !art.draw(&mut self.canvas, tile) {
            self.icon(index, IconKind::GridLauncher, rect, 20, glyph);
        }
    }
}
