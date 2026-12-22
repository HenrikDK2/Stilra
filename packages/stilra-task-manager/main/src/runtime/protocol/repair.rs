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

/// Cut `area` into strips that are painted one at a time, so the scratch pixels stay small:
/// all above the list, then as many whole rows as fit in the same height. A graph would be
/// drawn once for each strip it lies in, so a page of `graphs` stays in one piece.
pub(crate) fn strips(layout: &Layout, area: Rect, graphs: bool) -> impl Iterator<Item = Rect> {
    let bounds = layout.bounds;
    let (list, row) = (layout.list, layout.row_h.max(1));
    let rows = (list.y / row).max(1) * row;
    let mut top = bounds.y;

    std::iter::from_fn(move || {
        let bottom = if graphs {
            bounds.bottom()
        } else if top < list.y {
            list.y
        } else {
            let cut = top + rows - (top - list.y + layout.scroll_px) % row;
            // The footer belongs to the last rows.
            if cut >= list.bottom() {
                bounds.bottom()
            } else {
                cut
            }
        };
        let strip = Rect::from_edges(bounds.x, top, bounds.right(), bottom);
        top = bottom;

        (!strip.is_empty()).then(|| area.intersection(strip))
    })
    .filter(|strip| !strip.is_empty())
}

pub(super) fn remember(slot: &mut Option<Repair>, cards: Rect, partial: bool, damage: Rect) {
    if let Some(repair) = slot {
        repair.cards = repair.cards.union(cards);
        if partial {
            repair.rows = repair.rows.union(damage);
        }
    }
}

#[cfg(test)]
mod tests;
