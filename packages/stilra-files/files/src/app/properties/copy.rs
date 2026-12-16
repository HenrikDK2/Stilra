//! Keep each hit paired with the full public value from the last painted frame.
use std::cell::RefCell;

use stilra_app::{
    text_field::CopyStatus,
    ui::{
        Rect,
        interact::State as Interaction,
        widgets::{Brush, PropertyRow},
    },
};

use super::{State, actions::Target};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Field {
    Folder,
    Link,
    Size(usize),
    Date(usize),
    Media(usize),
    Checksum(usize),
    Storage(usize),
}

#[derive(Default)]
pub(super) struct Copies {
    rows: RefCell<Vec<(Field, Rect, String)>>,
    pub focus: Option<Field>,
    pub status: CopyStatus<Field>,
}

impl Copies {
    pub fn begin(&self) {
        self.rows.borrow_mut().clear();
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<Field> {
        self.rows
            .borrow()
            .iter()
            .find(|(_, rect, _)| rect.contains(x, y))
            .map(|row| row.0)
    }

    pub fn value(&self, key: Field) -> Option<String> {
        self.rows
            .borrow()
            .iter()
            .find(|row| row.0 == key)
            .map(|row| row.2.clone())
    }

    pub fn cycle(&mut self, reverse: bool) {
        let rows = self.rows.get_mut();
        let n = rows.len();
        if n == 0 {
            self.focus = None;
            return;
        }
        let current = rows.iter().position(|row| Some(row.0) == self.focus);
        let index = if reverse {
            (current.unwrap_or(0) + n - 1) % n
        } else {
            current.map_or(0, |i| (i + 1) % n)
        };
        self.focus = Some(rows[index].0);
    }
}

impl State {
    pub(super) fn property(&self, brush: &mut Brush, key: Field, row: PropertyRow<'_>) {
        let action = Some(Target::Copy(key));
        let target = row.feedback(self.copy.status.for_row(key)).paint(
            brush,
            Interaction {
                disabled: self.work.editing,
                hover: self.pointer.hovered() == action,
                pressed: self.pointer.pressed() == action,
                focus: self.copy.focus == Some(key),
                ..Default::default()
            },
        );
        if !target.is_empty() {
            self.copy
                .rows
                .borrow_mut()
                .push((key, target, row.source().to_owned()));
        }
    }
}
