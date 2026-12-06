//! Symbolic rail indicators and attention marks.

use super::Painter;
use crate::{
    providers::Indicator,
    widgets::{Colors, status::GLYPH},
};

use stilra_color::Rgba;
use stilra_raster::IconKind;
use stilra_ui::Rect;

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

        self.icon(index, glyph, rect, GLYPH, colors.icon);

        if indicator.badge.is_some() {
            self.indicator_dot(rect, colors.detail);
        }
    }

    pub(super) fn indicator_dot(&mut self, cell: Rect, color: Rgba) {
        let dot = Rect::new(cell.right() - 6, cell.y + 2, 5, 5);
        self.round(dot, 3, color, 0);
    }
}
