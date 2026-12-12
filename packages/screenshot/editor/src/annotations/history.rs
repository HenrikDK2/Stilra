use stilra_ui::Rgba;

use super::{HistoryAvailability, Mark};

enum Change {
    Remove,
    Add(Mark),
    Style {
        index: usize,
        color: Rgba,
        width: i32,
    },
}

impl Change {
    fn apply(self, marks: &mut Vec<Mark>) -> Self {
        match self {
            Self::Remove => Self::Add(marks.pop().expect("added mark")),
            Self::Add(mark) => {
                marks.push(mark);
                Self::Remove
            }
            Self::Style {
                index,
                color,
                width,
            } => Self::Style {
                index,
                color: std::mem::replace(&mut marks[index].color, color),
                width: std::mem::replace(&mut marks[index].width, width),
            },
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
}

impl History {
    pub(super) fn available(&self) -> HistoryAvailability {
        HistoryAvailability {
            undo: !self.undo.is_empty(),
            redo: !self.redo.is_empty(),
        }
    }

    pub(super) fn add(&mut self, marks: &mut Vec<Mark>, mark: Mark) {
        self.commit(marks, Change::Add(mark));
    }

    pub(super) fn restyle(&mut self, marks: &mut Vec<Mark>, index: usize, color: Rgba, width: i32) {
        if marks[index].color == color && marks[index].width == width {
            return;
        }

        self.commit(
            marks,
            Change::Style {
                index,
                color,
                width,
            },
        );
    }

    fn commit(&mut self, marks: &mut Vec<Mark>, change: Change) {
        self.undo.push(change.apply(marks));
        self.redo.clear();
    }

    pub(super) fn undo(&mut self, marks: &mut Vec<Mark>) {
        if let Some(change) = self.undo.pop() {
            self.redo.push(change.apply(marks));
        }
    }

    pub(super) fn redo(&mut self, marks: &mut Vec<Mark>) {
        if let Some(change) = self.redo.pop() {
            self.undo.push(change.apply(marks));
        }
    }
}
