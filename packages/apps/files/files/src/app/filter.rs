use files_core::{Entries, EntryId, Sort};

#[derive(Default)]
pub(super) struct Filter {
    pub query: Option<String>,
    kept: Vec<EntryId>,
}

impl Filter {
    pub fn begin(&mut self, entries: &Entries) {
        if self.query.is_none() {
            self.kept.clear();
            self.kept.extend(entries.selection());
            self.query = Some(String::new());
        }
    }

    pub fn apply(&self, entries: &mut Entries, sort: Sort, hidden: bool, folders_only: bool) {
        entries.view(sort, hidden, self.query.as_deref().unwrap_or_default());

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
    }
}
