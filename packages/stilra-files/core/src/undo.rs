use std::collections::VecDeque;

const LIMIT: usize = 64;

/// Bounded undo and redo history. Move a command only after it succeeds.
///
/// ```text
/// let mut log = files_core::UndoLog::default();
/// log.record("rename");
/// assert_eq!(log.undo(), Some(&"rename"));
/// log.did_undo();
/// assert_eq!(log.redo(), Some(&"rename"));
/// ```
pub struct UndoLog<T> {
    undo: VecDeque<T>,
    redo: Vec<T>,
}

impl<T> Default for UndoLog<T> {
    fn default() -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }
}

impl<T> UndoLog<T> {
    pub fn record(&mut self, command: T) {
        self.redo.clear();

        if self.undo.len() == LIMIT {
            self.undo.pop_front();
        }

        self.undo.push_back(command);
    }

    /// Both sides of the cursor can refer to an object recreated during replay.
    pub fn entries(&self) -> impl Iterator<Item = &T> {
        self.undo.iter().chain(&self.redo)
    }

    pub fn undo(&self) -> Option<&T> {
        self.undo.back()
    }

    pub fn redo(&self) -> Option<&T> {
        self.redo.last()
    }

    pub fn did_undo(&mut self) {
        self.redo.extend(self.undo.pop_back());
    }

    pub fn did_redo(&mut self) {
        self.undo.extend(self.redo.pop());
    }
}
