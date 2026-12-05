//! Rail status group: neutral card, separators, icon cells with level rings.

use super::Painter;
use crate::{
    providers::Indicator,
    widgets::{Colors, Rail},
};

use stilra_raster::IconKind;
use stilra_ui::{Rect, Theme};

/// Glyph size inside a 28 px cell.
const GLYPH: i32 = 18;

/// Ring around the glyph: 2 px wide, 1 px inside the cell.
const RING_WIDTH: i32 = 2;
const RING_INSET: i32 = 1;

impl Painter<'_> {
    /// The card behind the status cells, and its separators.
    pub(super) fn status_card(&mut self, rail: &Rail, theme: &Theme) {
        if rail.status.is_empty() {
            return;
        }

        self.round(rail.status, 14, theme.card, 0);

        for line in rail.status_lines {
            self.round(line, 0, theme.separator, 0);
        }
    }

    /// One status cell: glyph, level ring or unread dot. `drawer_open` flips the chevron.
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

        let level = indicator
            .percent
            .filter(|_| indicator.icon != IconKind::VolumeMute);

        if let Some(percent) = level {
            self.ui.gauge(
                rect.inset(RING_INSET),
                RING_WIDTH,
                percent,
                colors.outline,
                colors.detail,
            );
        }

        if indicator.badge.is_some() {
            let dot = Rect::new(rect.x + rect.width - 8, rect.y + 2, 6, 6);

            self.round(dot, 3, colors.detail, 0);
        }
    }
}
