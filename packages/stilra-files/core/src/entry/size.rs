use std::os::unix::ffi::OsStrExt;

use super::storage::Row;
use super::{Column, Entries, Entry, EntryId, Sort, UNKNOWN_SIZE};

impl Entries {
    pub fn needs_directory_size(&self, id: EntryId) -> bool {
        self.get(id)
            .is_some_and(|entry| entry.kind.is_directory() && !entry.directory_measured)
    }

    /// Shows the last measured folder sizes of a previous listing of this folder while
    /// they are measured again, so a refresh keeps sizes and order in place. Call before `view`.
    ///
    /// ```text
    /// use files_core::{Entries, Kind};
    ///
    /// let mut old = Entries::default();
    /// let id = old.push("data".as_ref(), Kind::Directory).unwrap();
    /// old.set_directory_size(id, Some(7));
    /// let mut new = Entries::default();
    /// let id = new.push("data".as_ref(), Kind::Directory).unwrap();
    /// new.inherit_directory_sizes(&old);
    /// assert_eq!(new.size(id), Some(7));
    /// assert!(new.needs_directory_size(id));
    /// ```
    pub fn inherit_directory_sizes(&mut self, previous: &Self) {
        let known: std::collections::HashMap<&[u8], u64> = previous
            .entries
            .iter()
            .filter(|entry| {
                entry.length > 0 && entry.kind.is_directory() && entry.size != UNKNOWN_SIZE
            })
            .map(|entry| (entry.name(&previous.names).as_bytes(), entry.size))
            .collect();

        if known.is_empty() {
            return;
        }

        let names = &self.names;

        for entry in &mut self.entries {
            if entry.length > 0
                && entry.kind.is_directory()
                && let Some(&size) = known.get(entry.name(names).as_bytes())
            {
                entry.size = size;
            }
        }

        if self.sort.is_some_and(|sort| sort.column == Column::Size) {
            self.sort = None;
        }
    }

    pub fn reset_directory_size(&mut self, id: EntryId) {
        if let Some(index) = id.position(&self.entries)
            && self.entries[index].kind.is_directory()
        {
            let entry = &mut self.entries[index];
            if entry.size != UNKNOWN_SIZE
                && self.sort.is_some_and(|sort| sort.column == Column::Size)
            {
                self.sort = None;
            }

            entry.size = UNKNOWN_SIZE;
            entry.directory_measured = false;
        }
    }

    /// Seed the initial sort without claiming that the subtree is unchanged.
    pub fn estimate_directory_size(&mut self, id: EntryId, bytes: u64) {
        if self.needs_directory_size(id)
            && let Some(index) = id.position(&self.entries)
        {
            self.entries[index].size = measured_size(Some(bytes));
            if self.sort.is_some_and(|sort| sort.column == Column::Size) {
                self.sort = None;
            }
        }
    }

    /// Records a completed scan like `set_directory_size`, but never moves the row, so a
    /// view that already shows its final order keeps it. A later sort orders by the new size.
    ///
    /// ```text
    /// use files_core::{Entries, Kind};
    ///
    /// let mut entries = Entries::default();
    /// let id = entries.push("data".as_ref(), Kind::Directory).unwrap();
    /// entries.set_directory_size_in_place(id, Some(7));
    /// assert_eq!(entries.size(id), Some(7));
    /// assert!(!entries.needs_directory_size(id));
    /// ```
    pub fn set_directory_size_in_place(&mut self, id: EntryId, bytes: Option<u64>) {
        if !self.needs_directory_size(id) {
            return;
        }

        let index = id.position(&self.entries).expect("pending directory entry");
        let entry = &mut self.entries[index];
        entry.directory_measured = true;

        let bytes = measured_size(bytes);
        if entry.size != bytes && self.sort.is_some_and(|sort| sort.column == Column::Size) {
            self.sort = None;
        }
        entry.size = bytes;
    }

    /// Records a completed scan, including unavailable results. Returns the row move, if any.
    pub fn set_directory_size(
        &mut self,
        id: EntryId,
        bytes: Option<u64>,
    ) -> Option<(usize, usize)> {
        if !self.needs_directory_size(id) {
            return None;
        }

        let index = id.position(&self.entries).expect("pending directory entry");
        self.entries[index].directory_measured = true;
        let bytes = measured_size(bytes);

        if self.entries[index].size == bytes {
            return None;
        }

        let Some(sort) = self.sort.filter(|sort| sort.column == Column::Size) else {
            self.entries[index].size = bytes;
            return None;
        };

        let ordered = position(&self.ordered, &self.entries, &self.names, id, sort);
        let visible = position(&self.visible, &self.entries, &self.names, id, sort);
        self.entries[index].size = bytes;

        if let Some(from) = ordered {
            move_row(&mut self.ordered, &self.entries, &self.names, from, sort);
        }

        visible.and_then(|from| {
            let to = move_row(&mut self.visible, &self.entries, &self.names, from, sort);
            (from != to).then_some((from, to))
        })
    }
}

// An inherited total is provisional. A failed scan must leave the size blank.
fn measured_size(bytes: Option<u64>) -> u64 {
    bytes.map_or(UNKNOWN_SIZE, |value| value.min(UNKNOWN_SIZE - 1))
}

fn position<T: Row>(
    rows: &[T],
    entries: &[Entry],
    names: &[u8],
    id: EntryId,
    sort: Sort,
) -> Option<usize> {
    let position = insertion(rows, entries, names, id, sort);
    rows.get(position)
        .is_some_and(|row| row.entry(entries).id == id)
        .then_some(position)
}

fn insertion<T: Row>(
    rows: &[T],
    entries: &[Entry],
    names: &[u8],
    id: EntryId,
    sort: Sort,
) -> usize {
    let wanted = id.entry(entries);
    rows.partition_point(|other| other.entry(entries).compare(wanted, names, sort).is_lt())
}

fn move_row<T: Row>(
    rows: &mut [T],
    entries: &[Entry],
    names: &[u8],
    from: usize,
    sort: Sort,
) -> usize {
    let id = rows[from].entry(entries).id;
    // The row occupied this position under its old key. Search the two sorted slices around it.
    let before = insertion(&rows[..from], entries, names, id, sort);

    if before < from {
        rows[before..=from].rotate_right(1);
        before
    } else {
        let after = from + insertion(&rows[from + 1..], entries, names, id, sort);
        rows[from..=after].rotate_left(1);
        after
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    fn reloading() -> (Entries, EntryId, EntryId) {
        let mut previous = Entries::default();
        let id = previous.push("Books".as_ref(), Kind::Directory).unwrap();
        previous.set_directory_size(id, Some(50));

        let mut entries = Entries::default();
        let books = entries.push("Books".as_ref(), Kind::Directory).unwrap();
        let music = entries.push("Music".as_ref(), Kind::Directory).unwrap();
        entries.inherit_directory_sizes(&previous);
        entries.set_directory_size(music, Some(80));
        entries.view(
            Sort {
                column: Column::Size,
                ..Sort::default()
            },
            false,
            "",
        );
        assert_eq!(entries.size(books), Some(50));
        assert_eq!(entries.visible(), &[books, music]);

        (entries, books, music)
    }

    #[test]
    fn failed_rescan_blanks_inherited_size_without_moving_settled_rows() {
        let (mut entries, books, music) = reloading();
        entries.set_directory_size_in_place(books, None);
        assert_eq!(entries.size(books), None);
        assert_eq!(entries.visible(), &[books, music]);
        assert!(!entries.needs_directory_size(books));
    }

    #[test]
    fn live_sort_moves_failed_rescan_to_unknown_sizes_and_allows_refresh() {
        let (mut entries, books, music) = reloading();
        let movement = entries.set_directory_size(books, None);
        assert_eq!(entries.size(books), None);
        assert_eq!(movement, Some((0, 1)));
        assert_eq!(entries.visible(), &[music, books]);
        assert!(!entries.needs_directory_size(books));

        entries.reset_directory_size(books);
        entries.set_directory_size(books, Some(25));
        assert_eq!(entries.size(books), Some(25));
        assert_eq!(entries.visible(), &[books, music]);
    }

    #[test]
    fn in_place_size_update_invalidates_size_sort_for_subsequent_view() {
        let (mut entries, books, music) = reloading();
        entries.set_directory_size_in_place(books, Some(200));
        // Row stays settled in place right after the in-place update.
        assert_eq!(entries.visible(), &[books, music]);

        // A later view under Column::Size must re-sort using the new size.
        entries.view(
            Sort {
                column: Column::Size,
                ..Sort::default()
            },
            false,
            "",
        );
        assert_eq!(entries.visible(), &[music, books]);
    }
}
