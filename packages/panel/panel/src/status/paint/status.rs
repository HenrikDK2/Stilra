//! Symbolic rail indicators and attention marks.

use super::Painter;
use crate::{
    providers::Indicator,
    widgets::{Colors, status::GLYPH},
};

use stilra_raster::IconKind;
use stilra_ui::{Rect, widgets::Badge};

impl Painter<'_> {
    /// One status cell. `drawer_open` flips the chevron.
    pub(super) fn status_cell(
        &mut self,
        index: usize,
        rect: Rect,
        indicator: Indicator,
        colors: &Colors,
        drawer_open: bool,
    ) {
        let glyph = match indicator.icon {
            IconKind::ChevronRight if drawer_open => IconKind::ChevronDown,
            IconKind::ChevronRight => IconKind::ChevronUp,
            other => other,
        };

        if glyph == IconKind::Brightness
            && let Some(percent) = indicator.percent
        {
            let clip = self.ui.clip();
            let glyph_rect = rect.place(GLYPH, GLYPH, 0.5, 0.5);
            let reading = Rect::new(
                glyph_rect.x,
                rect.y,
                GLYPH * i32::from(percent.min(100)) / 100,
                rect.height,
            );
            let mut dim = colors.icon;
            dim.alpha /= 3;
            self.icon(index, glyph, rect, GLYPH, dim);
            self.ui.set_clip(clip.intersection(reading));
            self.icon(index, glyph, rect, GLYPH, colors.icon);
            self.ui.set_clip(clip);
        } else if matches!(glyph, IconKind::BatteryExternal { .. }) {
            self.battery_icon(index, rect, glyph, [colors.icon, colors.detail]);
        } else {
            self.icon(index, glyph, rect, GLYPH, colors.icon);
        }

        if indicator.badge.is_some() {
            Badge::attention(&mut self.ui, rect, colors.detail);
        }
    }

    pub(crate) fn battery_icon(
        &mut self,
        index: usize,
        rect: Rect,
        glyph: IconKind,
        [ink, plug]: [stilra_color::Rgba; 2],
    ) {
        const SIZE: i32 = 21;

        if matches!(glyph, IconKind::BatteryExternal { .. }) {
            let clip = self.ui.clip();
            let x = rect.center().0;
            self.ui.set_clip(clip.intersection(Rect::from_edges(
                clip.x,
                clip.y,
                x - 4,
                clip.bottom(),
            )));
            self.icon(index, glyph, rect, SIZE, ink);
            self.ui.set_clip(clip.intersection(Rect::from_edges(
                x + 4,
                clip.y,
                clip.right(),
                clip.bottom(),
            )));
            self.icon(index, glyph, rect, SIZE, ink);
            self.ui.set_clip(clip);
            self.icon(index, IconKind::Plug, rect, 17, plug);
        } else {
            self.icon(index, glyph, rect, SIZE, ink);
        }
    }
}
