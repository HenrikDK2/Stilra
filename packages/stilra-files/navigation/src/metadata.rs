use std::ffi::OsString;

use files_core::{Entries, EntryId};
use files_ops::{lanes::Priority, listing::Metadata};

use super::{BATCH, Navigation};

fn needs_metadata(entries: &Entries, id: EntryId) -> bool {
    if entries.modified(id).is_some() {
        return false;
    }
    entries.kind(id).is_some_and(files_core::Kind::is_directory) || entries.size(id).is_none()
}

impl Navigation {
    #[cfg(test)]
    pub(crate) fn submit_metadata(
        &mut self,
        entries: &Entries,
        submit: impl FnOnce(Vec<OsString>, bool) -> bool,
    ) -> Option<bool> {
        self.submit_metadata_visible(entries, &[], |names, dirty, _| submit(names, dirty))
    }

    pub fn submit_metadata_visible(
        &mut self,
        entries: &Entries,
        visible: &[EntryId],
        submit: impl FnOnce(Vec<OsString>, bool, Priority) -> bool,
    ) -> Option<bool> {
        if !self.changed.is_empty() {
            let names: Vec<_> = self.changed.iter().cloned().collect();
            if !submit(names, true, Priority::Visible) {
                return None;
            }

            self.inflight_changes = std::mem::take(&mut self.changed);
            self.inflight_metadata = true;
            return Some(true);
        }

        let start = self.metadata?;
        let mut visible_ids = Vec::new();
        let mut visible_names = Vec::new();

        for &id in visible {
            if visible_names.len() >= BATCH {
                break;
            }

            if needs_metadata(entries, id)
                && !self.visible_metadata_sent.contains(&id)
                && let Some(name) = entries.name(id)
            {
                visible_ids.push(id);
                visible_names.push(OsString::from(name));
            }
        }

        if !visible_names.is_empty() {
            if !submit(visible_names, false, Priority::Visible) {
                return None;
            }

            self.visible_metadata_sent.extend(visible_ids);
            self.inflight_metadata = true;
            return Some(false);
        }

        let mut scanned = entries
            .indexed_from(start)
            .filter(|&(_, id)| needs_metadata(entries, id));
        let names: Vec<_> = scanned
            .by_ref()
            .take(BATCH)
            .filter_map(|(_, id)| entries.name(id).map(OsString::from))
            .collect();
        let next = scanned.next().map(|(index, _)| index);

        if names.is_empty() {
            self.metadata = next;
            return None;
        }

        if !submit(names, false, Priority::Metadata) {
            return None;
        }

        self.metadata = next;
        self.inflight_metadata = true;
        Some(false)
    }

    // A size-sorted listing already read metadata. Keep the refresh for
    // races and failed reads, but don't refilter and repaint an identical
    // intermediate batch. Watch replies and final batches have other work.
    pub fn unchanged_refresh(
        &self,
        entries: &Entries,
        rows: &[(OsString, Option<Metadata>)],
        change: bool,
    ) -> bool {
        self.size_settled
            && !change
            && self.metadata.is_some()
            && rows.iter().all(|(name, data)| {
                let (Some(data), Some(id)) = (data, entries.find(name)) else {
                    return false;
                };
                entries.kind(id) == Some(data.kind)
                    && entries.modified(id) == data.modified
                    && (data.kind.is_directory() || entries.size(id) == Some(data.size))
            })
    }

    // A reload can reuse the same path and file names. Only the current
    // batch can release this generation's slot or update its displayed rows.
    pub fn finish_metadata(&mut self, generation: u64) -> bool {
        if generation != self.generation || !self.inflight_metadata {
            return false;
        }
        self.inflight_metadata = false;
        self.inflight_changes.clear();
        true
    }

    pub fn interrupt_metadata(&mut self) {
        if self.inflight_metadata && self.inflight_changes.is_empty() {
            // The cursor already passed the batch whose reply is now stale.
            self.metadata = Some(0);
            self.visible_metadata_sent.clear();
        }
        for name in std::mem::take(&mut self.inflight_changes) {
            if self.changed.len() < BATCH {
                self.changed.insert(name);
            } else if !self.changed.contains(&name) {
                self.rescan = true;
            }
        }
        self.inflight_metadata = false;
    }
}

#[cfg(test)]
mod tests;
