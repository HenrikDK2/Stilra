use std::ffi::OsString;

use files_core::Column;
use files_ops::{lanes::Priority, listing::Metadata, loader::Task};
use stilra_sys::time::monotonic_ns;

use super::{App, BATCH, Direction};

impl App {
    pub fn queue_metadata(&mut self) {
        if self.navigation.pending.is_some() || self.navigation.inflight_metadata {
            return;
        }

        if self.navigation.rescan {
            self.relative_navigation(Direction::Reload);
            return;
        }

        let entries = &self.list.entries;
        let dirty = !self.navigation.changed.is_empty();

        let names = if dirty {
            std::mem::take(&mut self.navigation.changed)
                .into_iter()
                .collect::<Vec<_>>()
        } else if let Some(start) = self.navigation.metadata {
            let mut scanned = entries.indexed_from(start);
            let mut names = Vec::with_capacity(BATCH.min(entries.len()));

            for (_, id) in scanned.by_ref().take(BATCH) {
                if let Some(name) = entries.name(id) {
                    names.push(name.to_owned());
                }
            }

            self.navigation.metadata = scanned.next().map(|(index, _)| index);

            if names.is_empty() {
                self.metadata_complete();
            }

            names
        } else {
            return;
        };

        if names.is_empty() {
            return;
        }

        self.navigation.inflight_metadata = self.lanes.load(
            self.navigation.generation,
            self.mounts.device(self.current()),
            if dirty {
                Priority::Visible
            } else {
                Priority::Metadata
            },
            Task::Metadata(self.current().to_owned(), names),
        );
        self.metadata_for_change = dirty;
    }

    pub fn update_metadata(&mut self, rows: Vec<(OsString, Option<Metadata>)>) {
        if let Some(viewport) = &mut self.window.viewport {
            viewport.invalidate();
        }

        self.navigation.inflight_metadata = false;
        let change = self.metadata_for_change;
        let fade_from = self.animation_time();
        // Removing a file can shift visible rows before the next filter pass.
        let focus = crate::app::filter::Focus::capture(&self.list);
        let entries = &mut self.list.entries;
        let count = rows.len();
        let visible = self
            .layout
            .list
            .visible(entries.visible().len(), self.list.scroll);
        let mut reorder =
            change || matches!(self.settings.sort.column, Column::Size | Column::Modified);
        for (name, data) in rows {
            let id = entries.find(&name);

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

            match data {
                Some(data) => {
                    if let Some(id) = id.or_else(|| entries.push(&name, data.kind)) {
                        if change && data.kind.is_directory() {
                            self.navigation.folder_sizes.rewind();
                        }

                        reorder |= entries.kind(id) != Some(data.kind);
                        entries.set_kind(id, data.kind);
                        let blank = entries.size(id).is_none();
                        entries.set_metadata(id, data.size, data.modified);

                        if blank
                            && entries.size(id).is_some()
                            && let Some(now) = fade_from
                        {
                            self.list.size_fades.push((id, now));
                        }

                        if let Some(index) = visible
                            .clone()
                            .find(|&index| entries.visible().get(index) == Some(&id))
                        {
                            let row = self.layout.list.cell(index, self.list.scroll);
                            self.damage.add(row.intersection(self.layout.list.area()));
                        }
                    }
                }
                None if change => {
                    if let Some(id) = id {
                        entries.remove(id);
                    }
                }
                None => {}
            }
        }

        if reorder {
            self.apply_filter_preserving(focus);
            self.damage.add(self.layout.list.area());
            self.damage.add(self.layout.footer);
        }

        if change {
            self.pending_changes += count;
            self.space_after_change();
        } else if self.navigation.metadata.is_none() {
            if self.window.viewport.is_some()
                && self
                    .layout
                    .list
                    .max_scroll(self.list.entries.visible().len())
                    > 0
            {
                self.damage.add(self.layout.list.area());
            }

            self.metadata_complete();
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
