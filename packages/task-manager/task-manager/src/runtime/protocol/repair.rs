//! Geometry for repainting reused frame slots and recording their damage.

use super::super::{Repair, hover_damage, hover_rows};
use crate::{Hit, Layout};
use stilra_app::ui::Rect;

pub(super) struct Repaint<'a> {
    layout: &'a Layout,
    rows: Rect,
    old_tooltip: Rect,
}

impl<'a> Repaint<'a> {
    pub(super) fn new(layout: &'a Layout, dirty: bool, rows: Rect, old_tooltip: Rect) -> Self {
        Self {
            layout,
            rows: if dirty { Rect::default() } else { rows },
            old_tooltip,
        }
    }

    pub(super) fn band(
        &self,
        slot: Option<Repair>,
        hover: Hit,
        focus: Hit,
        graphs: &mut [Rect; 2],
    ) -> Rect {
        let layout = self.layout;
        let mut band = layout.bounds;
        if let Some(repair) = slot {
            graphs[0] = graphs[0].union(repair.cards);
            band = repair.rows.union(self.rows);
            if !band.is_empty() {
                let anchor = if hover == Hit::None { focus } else { hover };
                band = band.union(hover_rows(layout, Hit::None, anchor));
                band = hover_damage(layout.bounds, band, self.old_tooltip, Rect::default());
                if band.y <= layout.cards[0].bottom() {
                    band = layout.bounds;
                }
            }
        }
        band
    }

    pub(super) fn partial(&self) -> bool {
        !self.rows.is_empty()
    }

    pub(super) fn damage(&self, band: Rect, tooltip: Rect, graphs: [Rect; 2]) -> Rect {
        let bounds = self.layout.bounds;
        if self.partial() {
            hover_damage(bounds, self.rows, self.old_tooltip, tooltip)
        } else if band == bounds {
            bounds
        } else {
            graphs[0].union(graphs[1])
        }
    }
}

pub(super) fn remember(slot: &mut Option<Repair>, cards: Rect, partial: bool, damage: Rect) {
    if let Some(repair) = slot {
        repair.cards = repair.cards.union(cards);
        if partial {
            repair.rows = repair.rows.union(damage);
        }
    }
}
