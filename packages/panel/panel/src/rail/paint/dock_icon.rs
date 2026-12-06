//! App tile icons: the theme icon, else the app's initial on a round badge.

use super::Painter;
use crate::{desktop::Launches, text::Style};
use std::time::Instant;
use stilra_color::Rgba;
use stilra_icons::Icons;
use stilra_raster::IconKind;
use stilra_ui::{Rect, Text, Theme};

/// Logical size of an app icon inside its 44 px tile.
const DOCK_ICON_SIZE: i32 = 32;
/// Space between a smaller tile's edge and its icon.
const MIN_INSET: i32 = 6;

/// The icon side for `tile`: the design size, shrunk so it never reaches the tile edge.
fn icon_size(tile: Rect) -> i32 {
    let inner = tile.width.min(tile.height) - 2 * MIN_INSET;

    DOCK_ICON_SIZE.min(inner).max(1)
}

pub(crate) fn dock_icon_rect(tile: Rect) -> Rect {
    let side = icon_size(tile);
    tile.place(side, side, 0.5, 0.5)
}

impl Painter<'_> {
    /// Draws the icon of rail widget `index` when it is an app tile.
    pub(super) fn app_icon(
        &mut self,
        rail: &crate::widgets::Rail,
        index: usize,
        (icons, text, theme): (&mut Icons, &mut Text, &Theme),
        glyph: Rgba,
        launching: Option<(&Launches, Instant)>,
    ) {
        if let Some(app) = rail.app_at(index) {
            let rect = rail.widgets[index].rect;
            let badge = dock_icon_rect(rect);

            if let Some(path) = launching.and_then(|(launches, _)| launches.app_image(&app.key)) {
                if let Some(icon) = icons.app_image(path) {
                    self.ui.pixel_icon(icon, badge);
                } else {
                    self.ui.glyph(index, IconKind::Executable, badge, 24, glyph);
                }
            } else {
                self.dock_icon(rect, &app.key, icons, text, glyph);
            }

            if let Some((launches, now)) = launching
                && let Some(glow) = launches.glow(&app.key, now)
            {
                glow.paint(&mut self.ui, badge, theme);
            }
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
        let badge = dock_icon_rect(rect);
        let icon = badge.width;

        if self.ui.app_icon(icons, app_id, rect, icon) {
            return;
        }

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
