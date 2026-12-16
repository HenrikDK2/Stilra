//! Reclaim deleted metadata while preserving every externally held entry identity.

use super::{Entries, Entry, EntryId};

/// Amortize rebuilding a small, changing directory without retaining its whole history.
const MIN_DEAD_RECORDS: usize = 1024;

/// Internal sorting indexes address records directly, independently of public IDs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct RecordIndex(pub(super) u32);

pub(super) trait Row: Copy {
    fn entry(self, entries: &[Entry]) -> &Entry;
}

impl Row for RecordIndex {
    fn entry(self, entries: &[Entry]) -> &Entry {
        &entries[self.0 as usize]
    }
}

impl EntryId {
    pub(super) fn position(self, entries: &[Entry]) -> Option<usize> {
        // Fresh listings retain their original direct indexing. Reclaimed listings
        // keep insertion order, so lookup needs no separately allocated ID map.
        let direct = self.0.checked_sub(entries.first()?.id.0)? as usize;
        let index = if entries.get(direct).is_some_and(|entry| entry.id == self) {
            direct
        } else {
            entries.binary_search_by_key(&self, |entry| entry.id).ok()?
        };

        (entries[index].length > 0).then_some(index)
    }
}

impl Row for EntryId {
    fn entry(self, entries: &[Entry]) -> &Entry {
        &entries[self.position(entries).expect("live listing entry")]
    }
}

impl Entries {
    pub(super) fn reclaim_records(&mut self) -> bool {
        let dead = self.entries.len() - self.live;
        if dead < MIN_DEAD_RECORDS || dead <= self.live {
            return false;
        }

        let mut next = 0;
        let positions: Vec<_> = self
            .entries
            .iter()
            .map(|entry| {
                let position = RecordIndex(next);
                next += u32::from(entry.length > 0);
                position
            })
            .collect();
        for index in self.ordered.iter_mut().chain(&mut self.by_name) {
            *index = positions[index.0 as usize];
        }
        self.entries.retain(|entry| entry.length > 0);
        self.entries.shrink_to_fit();

        // Trim index high-water marks alongside the records, leaving room
        // for arrivals and for a filtered view to show all live names again.
        let room = self.live.saturating_mul(2);
        self.by_name.shrink_to(room);
        self.ordered.shrink_to(room);
        self.visible.shrink_to(room);
        true
    }
}
