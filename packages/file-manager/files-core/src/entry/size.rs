use super::{Column, Entries, Entry, EntryId, Sort, UNKNOWN_SIZE};

impl Entries {
    pub fn needs_directory_size(&self, id: EntryId) -> bool {
        self.get(id)
            .is_some_and(|entry| entry.kind.is_directory() && !entry.directory_measured)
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
