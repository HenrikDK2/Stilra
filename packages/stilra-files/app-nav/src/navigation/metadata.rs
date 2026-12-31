use std::ffi::OsString;

use files_core::Column;
use files_ops::{listing::Metadata, loader::Task};
use stilra_sys::time::monotonic_ns;

use files_app_state::{App, Host};

use super::Direction;

mod apply;

pub trait MetadataImpl {
    fn queue_metadata(&mut self);
    fn update_metadata(&mut self, generation: u64, rows: Vec<(OsString, Option<Metadata>)>);
    fn select_created(&mut self);
    fn metadata_complete(&self);
}

trait Local {
    fn finish_metadata_pass(&mut self, change: bool, count: usize);
}

impl<D: Host> MetadataImpl for App<D> {
    fn queue_metadata(&mut self) {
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

    fn update_metadata(&mut self, generation: u64, rows: Vec<(OsString, Option<Metadata>)>) {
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
        let scanning = self.navigation.metadata.is_some();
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

    /// Selects and reveals the item the owner just created once the listing shows it.
    fn select_created(&mut self) {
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

    fn metadata_complete(&self) {
        self.trace.emit(format_args!(
            "files-metadata n={} ns={}",
            self.list.entries.len(),
            monotonic_ns() - self.navigation.metadata_start
        ));
    }
}

impl<D: Host> Local for App<D> {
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
}

#[cfg(test)]
#[path = "metadata/tests/removal.rs"]
mod removal;
