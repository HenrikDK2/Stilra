use std::ffi::OsString;

use files_core::{Column, Entries};
use files_ops::{lanes::Priority, listing::Metadata, loader::Task};
use stilra_sys::time::monotonic_ns;

use super::{App, BATCH, Direction, Navigation};

impl Navigation {
    fn submit_metadata(
        &mut self,
        entries: &Entries,
        submit: impl FnOnce(Vec<OsString>, bool) -> bool,
    ) -> Option<bool> {
        let dirty = !self.changed.is_empty();
        let (names, next) = if dirty {
            (self.changed.iter().cloned().collect(), self.metadata)
        } else {
            let start = self.metadata?;
            let mut scanned = entries.indexed_from(start);
            let names: Vec<_> = scanned
                .by_ref()
                .take(BATCH)
                .filter_map(|(_, id)| entries.name(id).map(OsString::from))
                .collect();
            (names, scanned.next().map(|(index, _)| index))
        };

        if names.is_empty() {
            self.metadata = next;
            return None;
        }
        if !submit(names, dirty) {
            return None;
        }

        if dirty {
            self.inflight_changes = std::mem::take(&mut self.changed);
        } else {
            self.metadata = next;
        }
        self.inflight_metadata = true;
        Some(dirty)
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
    fn finish_metadata(&mut self, generation: u64) -> bool {
        if generation != self.generation || !self.inflight_metadata {
            return false;
        }
        self.inflight_metadata = false;
        self.inflight_changes.clear();
        true
    }

    pub(super) fn interrupt_metadata(&mut self) {
        if self.inflight_metadata && self.inflight_changes.is_empty() {
            // The cursor already passed the batch whose reply is now stale.
            self.metadata = Some(0);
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
        if self.navigation.pending.is_some() || self.navigation.inflight_metadata {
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
        let lanes = &mut self.lanes;
        let submitted = self
            .navigation
            .submit_metadata(&self.list.entries, |names, dirty| {
                lanes.load(
                    generation,
                    device,
                    if dirty {
                        Priority::Visible
                    } else {
                        Priority::Metadata
                    },
                    Task::Metadata(path, names),
                )
            });

        if let Some(dirty) = submitted {
            self.metadata_for_change = dirty;
        } else if scanning && self.navigation.metadata.is_none() {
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
        let mut removed = false;
        let mut reorder = !scanning
            && !change
            && matches!(self.settings.sort.column, Column::Size | Column::Modified);
        for (name, data) in rows {
            let id = entries.find(&name);

            if change
                && let Some(program) = crate::app::grid::companion_program(&name)
                && let Some(program) = entries.find(program)
            {
                self.thumbnails.invalidate(program);
            }

            if change && let Some(id) = id {
                self.thumbnails.invalidate(id);

                // A settled size order keeps the last measured size until the next reload.
                if !self.navigation.size_settled
                    && entries.kind(id).is_some_and(files_core::Kind::is_directory)
                {
                    self.navigation.folder_sizes.invalidate(Some(id));
                    entries.reset_directory_size(id);
                }
            }

            let Some(data) = data else {
                if change && let Some(id) = id {
                    entries.remove(id);
                    removed = true;
                }
                continue;
            };
            let created = id.is_none();
            let Some(id) = id.or_else(|| entries.push(&name, data.kind)) else {
                continue;
            };

            if change && data.kind.is_directory() {
                self.navigation.folder_sizes.rewind();
            }

            reorder |= created
                || crate::app::filter::sort_key_changed(
                    entries,
                    id,
                    &data,
                    self.settings.sort.column,
                    change,
                );
            entries.set_kind(id, data.kind);
            let blank = entries.size(id).is_none();
            entries.set_metadata(id, data.size, data.modified);

            if let Some(&index) = visible_rows.get(&id) {
                if blank
                    && entries.size(id).is_some()
                    && let Some(now) = fade_from
                {
                    self.list.size_fades.insert(id, now);
                }

                let row = self.layout.list.cell(index, self.list.scroll);
                self.damage.add(row.intersection(self.layout.list.area()));
            }
        }

        if reorder {
            self.apply_filter_preserving(focus);
            self.damage.add(self.layout.list.area());
            self.damage.add(self.layout.footer);
        } else if removed {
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
    fn select_created(&mut self) {
        let Some(name) = self.ops.created.as_ref() else {
            return;
        };

        let Some(id) = self.list.entries.find(name) else {
            return;
        };

        if let Some(row) = self
            .list
            .entries
            .visible()
            .iter()
            .position(|&entry| entry == id)
        {
            self.ops.created = None;
            self.list.choose(row, self.layout, false, false);
            self.damage.add(self.layout.list.area());
        }
    }

    fn metadata_complete(&self) {
        self.trace.emit(format_args!(
            "files-metadata n={} ns={}",
            self.list.entries.len(),
            monotonic_ns() - self.navigation.metadata_start
        ));
    }
}

#[cfg(test)]
mod tests;
