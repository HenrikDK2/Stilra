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
    fn apply(self, marks: &mut Vec<Mark>) -> Option<Self> {
        match self {
            Self::Remove => marks.pop().map(Self::Add),
            Self::Add(mark) => {
                marks.push(mark);
                Some(Self::Remove)
            }
            Self::Style {
                index,
                color,
                width,
            } => marks.get_mut(index).map(|mark| Self::Style {
                index,
                color: std::mem::replace(&mut mark.color, color),
                width: std::mem::replace(&mut mark.width, width),
            }),
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
}

impl History {
    #[inline]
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
        let Some(mark) = marks.get(index) else {
            return;
        };
        if mark.color == color && mark.width == width {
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
        if let Some(inverse) = change.apply(marks) {
            self.undo.push(inverse);
            self.redo.clear();
        }
    }

    pub(super) fn undo(&mut self, marks: &mut Vec<Mark>) {
        if let Some(change) = self.undo.pop()
            && let Some(inverse) = change.apply(marks)
        {
            self.redo.push(inverse);
        }
    }

    pub(super) fn redo(&mut self, marks: &mut Vec<Mark>) {
        if let Some(change) = self.redo.pop()
            && let Some(inverse) = change.apply(marks)
        {
            self.undo.push(inverse);
        }
    }
}
