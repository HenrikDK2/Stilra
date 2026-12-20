use files_core::{Entries, EntryId, Sort};
use stilra_app::ui::TextEdit;

use super::List;

/// A cursor and its range anchor follow entries, even if the rows move independently.
#[derive(Clone, Copy, Default)]
pub(super) struct Focus {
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
pub(super) struct Filter {
    pub query: Option<TextEdit>,
    kept: Vec<EntryId>,
    pub original_focus: Focus,
}

impl Filter {
    pub fn begin(&mut self, list: &List) {
        if self.query.is_none() {
            self.kept.clear();
            self.kept.extend(list.entries.selection());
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

        entries.clear_selection();

        for id in self.kept.drain(..) {
            entries.select(id, true);
        }

        true
    }

    pub fn clear(&mut self) {
        self.query = None;
        self.kept.clear();
        self.original_focus = Focus::default();
    }
}

pub(super) fn sort_key_changed(
    entries: &Entries,
    id: EntryId,
    data: &files_ops::listing::Metadata,
    column: files_core::Column,
    change: bool,
) -> bool {
    if entries.kind(id) != Some(data.kind) {
        return true;
    }
    change
        && match column {
            files_core::Column::Size => {
                !data.kind.is_directory() && entries.size(id) != Some(data.size)
            }
            files_core::Column::Modified => entries.modified(id) != data.modified,
            files_core::Column::Name | files_core::Column::Type => false,
        }
}
