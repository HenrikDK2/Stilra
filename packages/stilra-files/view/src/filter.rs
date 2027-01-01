use files_core::{Entries, EntryId, Sort};
use stilra_app::ui::TextEdit;

use crate::list::List;

/// A cursor and its range anchor follow entries, even if the rows move independently.
#[derive(Clone, Copy, Default)]
pub struct Focus {
    cursor: Option<EntryId>,
    anchor: Option<EntryId>,
}

impl Focus {
    pub fn capture(list: &List) -> Self {
        let id = |row: usize| list.entries.visible().get(row).copied();

        Self {
            cursor: list.cursor.and_then(id),
            anchor: list.anchor.and_then(id),
        }
    }

    pub fn restore(self, list: &mut List) {
        let visible = list.entries.visible();
        let row = |id| visible.iter().position(|&entry| entry == id);
        list.cursor = self.cursor.and_then(row);
        list.anchor = if self.anchor == self.cursor {
            list.cursor
        } else {
            self.anchor.and_then(row)
        };
    }
}

#[derive(Default)]
pub struct Filter {
    pub query: Option<TextEdit>,
    kept: Vec<EntryId>,
    applied: String,
    matcher: Option<stilra_os_files::filename::Filter>,
    pub original_focus: Focus,
}

impl Filter {
    pub fn text_changed(&mut self) -> bool {
        let text = self.query.as_ref().map_or("", TextEdit::value);
        if self.applied == text {
            return false;
        }

        self.applied.clear();
        self.applied.push_str(text);
        self.matcher = (!text.is_empty()).then(|| stilra_os_files::filename::Filter::new(text));
        true
    }

    pub fn matches(&self, name: &std::ffi::OsStr) -> bool {
        self.matcher
            .as_ref()
            .is_none_or(|filter| filter.matches(name))
    }

    pub fn begin(&mut self, list: &List) {
        if self.query.is_none() {
            self.kept.clear();
            self.kept.extend(list.entries.selection());
            self.applied.clear();
            self.original_focus = Focus::capture(list);
            self.query = Some(TextEdit::new(String::new(), 0));
        }
    }

    pub fn apply(&self, entries: &mut Entries, sort: Sort, hidden: bool, folders_only: bool) {
        entries.view(
            sort,
            hidden,
            self.query.as_ref().map_or("", TextEdit::value),
        );

        if folders_only {
            entries.retain_folders();
        }
    }

    pub fn close(&mut self, entries: &mut Entries) -> bool {
        if self.query.take().is_none() {
            return false;
        }

        self.applied.clear();
        self.matcher = None;
        entries.clear_selection();

        for id in self.kept.drain(..) {
            entries.select(id, true);
        }

        true
    }

    pub fn clear(&mut self) {
        self.query = None;
        self.applied.clear();
        self.matcher = None;
        self.kept.clear();
        self.original_focus = Focus::default();
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn caret_selection_and_blur_do_not_refilter() {
    let mut filter = Filter::default();
    filter.begin(&List::default());
    filter.query.as_mut().unwrap().insert('x');
    assert!(filter.text_changed());
    let query = filter.query.as_mut().unwrap();
    query.select_all();
    query.stop_caret();
    assert!(!filter.text_changed());
    filter.query.as_mut().unwrap().insert('y');
    assert!(filter.text_changed());
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn closing_or_clearing_releases_applied_query() {
    let mut filter = Filter::default();
    for close in [true, false] {
        let mut list = List::default();
        filter.begin(&list);
        filter.query.as_mut().unwrap().insert('x');
        assert!(filter.text_changed());
        if close {
            assert!(filter.close(&mut list.entries));
        } else {
            filter.clear();
        }

        assert!(filter.applied.is_empty());
    }
}
