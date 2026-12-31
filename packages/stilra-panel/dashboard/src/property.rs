//! Read-only copyable property state for detail cards (e.g. Ethernet).
use crate::{
    details::{CardFocus, Kind, Options},
    drawer::CardHit,
};
use std::cell::RefCell;
use stilra_app::text_field::CopyStatus;
use stilra_ui::{Brush, Rect, interact, widgets::PropertyRow};
use stilra_wlclient::monotonic_ns;

#[derive(Default)]
pub struct Properties {
    pub status: CopyStatus<usize>,
    pub pending: Option<usize>,
    // Card painting borrows its model. Remember the exact measured target and
    // reject it if layout moves before the next paint.
    targets: RefCell<Vec<(Rect, Rect)>>,
}

impl Options {
    pub fn offer_property(&mut self, offer: impl FnOnce(&str) -> bool) -> bool {
        let Some(index) = self.properties.pending.take() else {
            return false;
        };
        let Some(row) = self
            .rows
            .get(index)
            .filter(|row| row.kind == Kind::Property)
        else {
            return false;
        };
        let success = offer(&row.note);
        self.properties.status.set(index, success, monotonic_ns());
        true
    }

    pub fn paint_property(
        &self,
        brush: &mut Brush,
        index: usize,
        rect: Rect,
        hit: Option<CardHit>,
    ) {
        let row = &self.rows[index];
        let state = interact::State {
            hover: hit == Some(CardHit::Row(index)),
            focus: self.focus == CardFocus::Row && self.selected == index,
            ..Default::default()
        };
        let target = PropertyRow::new(rect, &row.label, &row.note, 200 + index)
            .positive(row.active)
            .feedback(self.properties.status.for_row(index))
            .paint(brush, state);
        let mut targets = self.properties.targets.borrow_mut();
        if targets.len() <= index {
            targets.resize(index + 1, Default::default());
        }
        targets[index] = (rect, target);
    }
}

impl Properties {
    #[inline]
    pub fn contains(&self, index: usize, rect: Rect, x: i32, y: i32) -> bool {
        self.targets
            .borrow()
            .get(index)
            .is_some_and(|&(painted, target)| painted == rect && target.contains(x, y))
    }

    #[inline]
    pub fn painted_target(&self, index: usize) -> Option<(Rect, Rect)> {
        self.targets.borrow().get(index).copied()
    }
}
