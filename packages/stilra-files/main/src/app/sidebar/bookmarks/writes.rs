use super::{App, EDIT_TOKEN, Edit, Editor};
use files_ops::{lanes::Priority, loader::Task};

// Bound only the wait for queue admission. An accepted write gets its reply.
const CLOSE_WAIT_NS: u64 = 300_000_000;

impl Editor {
    fn submit(&mut self, enqueue: impl FnOnce(Task) -> bool) -> bool {
        if self.writing.is_some() {
            return true;
        }
        let Some((file, edit)) = self.pending.front().cloned() else {
            return true;
        };

        let restoring = matches!(edit, Edit::Restore(..));
        let target = file.clone();
        if !enqueue(Task::BookmarkEdit(Box::new(move || edit.write(&target)))) {
            return false;
        }

        self.pending.pop_front();
        self.writing = Some((file, restoring));
        self.rejected_until = None;
        true
    }

    fn close_deadline(&mut self, now: u64) -> Result<Option<u64>, usize> {
        if self.writing.is_some() || self.pending.is_empty() {
            return Ok(None);
        }

        let due = *self
            .rejected_until
            .get_or_insert(now.saturating_add(CLOSE_WAIT_NS));
        if now < due {
            return Ok(Some(due));
        }

        let count = self.pending.len();
        self.pending.clear();
        Err(count)
    }
}

impl App {
    pub(in crate::app) fn write_bookmark(&mut self) {
        if !self
            .sidebar
            .edits
            .submit(|task| self.lanes.load(EDIT_TOKEN, None, Priority::Visible, task))
            && self.status != "Bookmark loader is busy"
        {
            self.report("Bookmark loader is busy".into());
            self.close_bookmark_gap();
        }
    }

    pub(in crate::app) fn finish_bookmarks_on_close(&mut self, now: u64) -> Option<u64> {
        self.write_bookmark();
        match self.sidebar.edits.close_deadline(now) {
            Ok(due) => due,
            Err(count) => {
                self.report(format!(
                    "Could not save {count} bookmark edits before closing: loader stayed busy"
                ));
                None
            }
        }
    }
}

#[test]
fn rejected_bookmark_close_retries_then_reports_timeout() {
    for accepted in [false, true] {
        let mut editor = Editor::default();
        editor
            .pending
            .push_back(("/tmp/bookmarks".into(), Edit::Remove("/tmp/gone".into())));
        assert!(!editor.submit(|_| false));
        assert!(editor.writing());
        let due = editor.close_deadline(10).unwrap().unwrap();
        assert_eq!(editor.close_deadline(due - 1), Ok(Some(due)));
        assert_eq!(editor.submit(|_| accepted), accepted);
        if accepted {
            assert_eq!(editor.close_deadline(due), Ok(None));
            assert!(editor.writing.is_some());
        } else {
            assert_eq!(editor.close_deadline(due), Err(1));
            assert!(!editor.writing());
        }
    }
}
