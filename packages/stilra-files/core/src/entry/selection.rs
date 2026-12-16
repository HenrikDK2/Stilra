use super::{Entries, EntryId};

impl Entries {
    pub fn selected(&self, id: EntryId) -> bool {
        self.selected.contains(&id)
    }

    pub fn selection(&self) -> impl Iterator<Item = EntryId> + '_ {
        self.selected.iter().copied()
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
    }

    pub fn select(&mut self, id: EntryId, toggle: bool) {
        if !toggle {
            self.selected.clear();
        }

        if self.get(id).is_some() && (!toggle || !self.selected.remove(&id)) {
            self.selected.insert(id);
        }
    }

    pub fn select_range(&mut self, start: usize, end: usize) {
        if let Some(range) = self.visible.get(start.min(end)..=start.max(end)) {
            self.selected.clear();
            self.selected.extend(range);
        }
    }

    pub fn select_visible(&mut self, invert: bool) {
        for &id in &self.visible {
            if !invert || !self.selected.remove(&id) {
                self.selected.insert(id);
            }
        }
    }
}
