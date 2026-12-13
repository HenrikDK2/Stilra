use std::cmp::Ordering;

use super::storage::Row;
use super::*;
use stilra_os::filename::{Filter, natural_cmp};

impl Entries {
    pub fn view(&mut self, sort: Sort, hidden: bool, query: &str) {
        let filter = Filter::new(query);
        let names = &self.names;
        let entries = &self.entries;

        if !self.names_indexed {
            self.by_name
                .extend(entries.iter().enumerate().filter_map(|(index, entry)| {
                    (entry.length > 0).then_some(RecordIndex(index as u32))
                }));
            self.by_name.sort_unstable_by(|left, right| {
                left.entry(entries)
                    .name(names)
                    .cmp(right.entry(entries).name(names))
            });
            self.names_indexed = true;
        }

        if self.sort != Some(sort) {
            let compare = |left: &RecordIndex, right: &RecordIndex| {
                left.entry(entries)
                    .compare(right.entry(entries), names, sort)
            };
            // Byte order already matches many numbered series. Verify natural
            // order first, preserving the original sort for ties or mismatches.
            if sort.column == Column::Name
                && self
                    .by_name
                    .is_sorted_by(|left, right| compare(left, right).is_lt())
            {
                self.ordered.clone_from(&self.by_name);
            } else {
                self.ordered.clear();
                self.ordered
                    .extend(entries.iter().enumerate().filter_map(|(index, entry)| {
                        (entry.length > 0).then_some(RecordIndex(index as u32))
                    }));
                self.ordered.sort_unstable_by(compare);
            }
            self.sort = Some(sort);
        }

        self.visible.clear();
        self.visible.extend(self.ordered.iter().filter_map(|index| {
            let entry = index.entry(entries);
            entry.matches(names, hidden, &filter).then_some(entry.id)
        }));
    }

    pub fn visible(&self) -> &[EntryId] {
        &self.visible
    }

    pub fn retain_folders(&mut self) {
        self.visible
            .retain(|id| id.entry(&self.entries).kind.is_directory());
    }

    pub fn retain_visible(&mut self, mut retain: impl FnMut(&OsStr, Kind) -> bool) {
        self.visible.retain(|id| {
            let entry = id.entry(&self.entries);
            retain(entry.name(&self.names), entry.kind)
        });
    }
}

impl Entry {
    fn matches(&self, names: &[u8], hidden: bool, filter: &Filter) -> bool {
        let name = self.name(names);
        (hidden || !name.as_bytes().starts_with(b".")) && filter.matches(name)
    }

    pub(super) fn compare(&self, other: &Self, names: &[u8], sort: Sort) -> Ordering {
        if sort.folders_first && self.kind.is_directory() != other.kind.is_directory() {
            return other.kind.is_directory().cmp(&self.kind.is_directory());
        }

        if sort.column == Column::Size {
            let pending = (self.size == UNKNOWN_SIZE).cmp(&(other.size == UNKNOWN_SIZE));

            if pending != Ordering::Equal {
                return pending;
            }
        }

        let name = || natural_cmp(self.name(names), other.name(names));

        let order = match sort.column {
            Column::Name => Ordering::Equal,
            Column::Size => self
                .size
                .cmp(&other.size)
                .then_with(name)
                .then_with(|| self.name(names).cmp(other.name(names))),
            Column::Modified => self.modified.cmp(&other.modified),
            Column::Type => self.kind.cmp(&other.kind),
        }
        .then_with(name);

        if sort.descending {
            order.reverse()
        } else {
            order
        }
    }
}
