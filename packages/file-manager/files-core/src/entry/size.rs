use std::os::unix::ffi::OsStrExt;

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

        self.sort = None;
    }

    pub fn reset_directory_size(&mut self, id: EntryId) {
        if let Some(entry) = self.entries.get_mut(id.0 as usize)
            && entry.length > 0
            && entry.kind.is_directory()
        {
            if entry.size != UNKNOWN_SIZE
                && self.sort.is_some_and(|sort| sort.column == Column::Size)
            {
                self.sort = None;
            }

            entry.size = UNKNOWN_SIZE;
            entry.directory_measured = false;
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

        let entry = &mut self.entries[id.0 as usize];
        entry.directory_measured = true;

        if let Some(bytes) = bytes {
            entry.size = bytes.min(UNKNOWN_SIZE - 1);
        }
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

        let index = id.0 as usize;
        self.entries[index].directory_measured = true;
        let bytes = bytes?.min(UNKNOWN_SIZE - 1);
        let Some(sort) = self.sort.filter(|sort| sort.column == Column::Size) else {
            self.entries[index].size = bytes;
            return None;
        };

        let position = |rows: &[EntryId]| {
            let position = insertion(rows, &self.entries, &self.names, id, sort);
            (rows.get(position) == Some(&id)).then_some(position)
        };

        let ordered = position(&self.ordered);
        let visible = position(&self.visible);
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

fn insertion(rows: &[EntryId], entries: &[Entry], names: &[u8], id: EntryId, sort: Sort) -> usize {
    rows.partition_point(|other| {
        entries[other.0 as usize]
            .compare(&entries[id.0 as usize], names, sort)
            .is_lt()
    })
}

fn move_row(
    rows: &mut [EntryId],
    entries: &[Entry],
    names: &[u8],
    from: usize,
    sort: Sort,
) -> usize {
    let id = rows[from];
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
