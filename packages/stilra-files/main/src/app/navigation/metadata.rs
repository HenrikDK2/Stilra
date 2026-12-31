use std::ffi::OsString;

use files_core::{Column, Entries, EntryId};
use files_ops::{lanes::Priority, listing::Metadata, loader::Task};
use stilra_sys::time::monotonic_ns;

use super::{App, BATCH, Direction, Navigation};

mod apply;

fn needs_metadata(entries: &Entries, id: EntryId) -> bool {
    if entries.modified(id).is_some() {
        return false;
    }
    entries.kind(id).is_some_and(files_core::Kind::is_directory) || entries.size(id).is_none()
}

impl Navigation {
    #[cfg(test)]
    fn submit_metadata(
        &mut self,
        entries: &Entries,
        submit: impl FnOnce(Vec<OsString>, bool) -> bool,
    ) -> Option<bool> {
        self.submit_metadata_visible(entries, &[], |names, dirty, _| submit(names, dirty))
    }

    pub(super) fn submit_metadata_visible(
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
    fn unchanged_refresh(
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
    pub(super) fn finish_metadata(&mut self, generation: u64) -> bool {
        if generation != self.generation || !self.inflight_metadata {
            return false;
        }
        self.inflight_metadata = false;
        self.inflight_changes.clear();
        true
    }

    pub(in crate::app) fn interrupt_metadata(&mut self) {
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

impl App {
    pub fn queue_metadata(&mut self) {
        if self.search.active()
            || self.navigation.pending.is_some()
            || self.navigation.inflight_metadata
        {
            return;
        }

        if self.navigation.rescan {
            self.relative_navigation(Direction::Reload);
            return;
        }
        if self.navigation.changed.is_empty() && self.navigation.metadata.is_none() {
            return;
        }

        let path = self.current().to_owned();
        let device = self.mounts.device(&path);
        let generation = self.navigation.generation;
        let scanning = self.navigation.metadata.is_some();
        let rows = self.list.entries.visible();
        let range = self.layout.list.visible(rows.len(), self.list.scroll);
        let visible = &rows[range];
        let lanes = &mut self.lanes;
        let submitted = self.navigation.submit_metadata_visible(
            &self.list.entries,
            visible,
            |names, _dirty, priority| {
                lanes.load(generation, device, priority, Task::Metadata(path, names))
            },
        );

        if let Some(dirty) = submitted {
            self.metadata_for_change = dirty;
        } else if scanning && self.navigation.metadata.is_none() {
            if matches!(self.settings.sort.column, Column::Size | Column::Modified) {
                let focus = crate::app::filter::Focus::capture(&self.list);
                self.apply_filter_preserving(focus);
                self.damage.add(self.layout.list.area());
            }

            self.metadata_complete();
        }
    }

    pub fn update_metadata(&mut self, generation: u64, rows: Vec<(OsString, Option<Metadata>)>) {
        if !self.navigation.finish_metadata(generation) {
            return;
        }
        if let Some(viewport) = &mut self.window.viewport {
            viewport.invalidate();
        }

        let change = self.metadata_for_change;
        if self.settings.sort.column == Column::Size
            && self
                .navigation
                .unchanged_refresh(&self.list.entries, &rows, change)
            && !self.cancel_marquee()
        {
            return;
        }
        let fade_from = self.animation_time();
        // Removing a file can shift visible rows before the next filter pass.
        let focus = crate::app::filter::Focus::capture(&self.list);
        let entries = &mut self.list.entries;
        let count = rows.len();
        let visible = self
            .layout
            .list
            .visible(entries.visible().len(), self.list.scroll);
        let visible_rows: std::collections::HashMap<_, _> = visible
            .filter_map(|index| entries.visible().get(index).map(|&id| (id, index)))
            .collect();
        // The initial scan keeps the listing order until its last batch lands, then sorts once.
        // opt-switch: owner=lead since=2026-12-17
        let scanning = stilra_sys::opt!("files-sort-once") && self.navigation.metadata.is_some();
        if scanning {
            stilra_sys::opt_active!("files-sort-once");
        }
        let ctx = apply::BatchContext {
            column: self.settings.sort.column,
            change,
            scanning,
            size_settled: self.navigation.size_settled,
            visible_rows: &visible_rows,
        };
        let (thumbnails, folder_sizes) = (&mut self.thumbnails, &mut self.navigation.folder_sizes);
        let (size_fades, damage) = (&mut self.list.size_fades, &mut self.damage);
        let (list_layout, scroll) = (self.layout.list, self.list.scroll);
        let outcome = apply::apply_metadata_rows(
            entries,
            rows,
            ctx,
            |event| match event {
                apply::RowEvent::Invalidate {
                    companion,
                    id,
                    folder,
                } => {
                    if let Some(program) = companion {
                        thumbnails.invalidate(program);
                    }
                    if let Some(id) = id {
                        thumbnails.invalidate(id);
                        if folder {
                            folder_sizes.invalidate(Some(id));
                        }
                    }
                }
                apply::RowEvent::DirectoryAdded => folder_sizes.rewind(),
            },
            |id, index, faded_in| {
                if faded_in && let Some(now) = fade_from {
                    size_fades.insert(id, now);
                }
                let row = list_layout.cell(index, scroll);
                damage.add(row.intersection(list_layout.area()));
            },
        );

        if outcome.reorder {
            self.apply_filter_preserving(focus);
            self.damage.add(self.layout.list.area());
            self.damage.add(self.layout.footer);
        } else if outcome.removed {
            self.finish_removal(focus);
        }

        self.finish_metadata_pass(change, count);
    }

    fn finish_metadata_pass(&mut self, change: bool, count: usize) {
        self.select_created();
        if change {
            self.pending_changes += count;
            self.space_after_change();
        } else if self.navigation.metadata.is_none() {
            if self.window.viewport.is_some()
                && self.layout.max_scroll(self.list.entries.visible().len()) > 0
            {
                self.damage.add(self.layout.list.area());
            }
            self.metadata_complete();
        }
    }

    /// Selects and reveals the item the owner just created once the listing shows it.
    pub(in crate::app) fn select_created(&mut self) {
        if self.search.active() {
            return;
        }
        if let Some(row) = self
            .ops
            .created_row(self.navigation.history.path(), &self.list.entries)
        {
            self.list.choose(row, self.layout, false, false);
            self.damage.add(self.layout.list.area());
        }
    }

    pub(super) fn metadata_complete(&self) {
        self.trace.emit(format_args!(
            "files-metadata n={} ns={}",
            self.list.entries.len(),
            monotonic_ns() - self.navigation.metadata_start
        ));
    }
}

#[cfg(test)]
mod tests;
