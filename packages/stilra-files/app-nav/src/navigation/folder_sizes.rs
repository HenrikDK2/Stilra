use std::sync::{Arc, atomic::AtomicBool};

use files_core::{
    Column,
    folder_sizes::{MAX_INFLIGHT, Scan},
};
use files_ops::folder_size::{FolderSizePriority, FolderSizeRequest};

use files_app_state::{App, Host};

pub mod apply;
mod lookahead;

use lookahead::LookaheadImpl;

pub trait FolderSizesImpl {
    fn queue_folder_size(&mut self);
    fn damage_size_fades(&mut self, now: u64);
}

impl<D: Host> FolderSizesImpl for App<D> {
    fn queue_folder_size(&mut self) {
        if self.list.scroll != self.navigation.folder_sizes.last_scroll {
            self.navigation.folder_sizes.last_scroll = self.list.scroll;
            self.navigation.folder_sizes.cancel_lookahead();
        }

        if self.search.active()
            || self.navigation.folder_sizes.unavailable
            || self.navigation.pending.is_some()
            || self.navigation.rescan
            || self.window.closed
            || self.picker.is_some()
        {
            self.navigation.folder_sizes.cancel_lookahead();
            return;
        }

        if self.settings.grid.active && self.settings.sort.column != Column::Size {
            self.queue_idle_lookahead();
            return;
        }

        let generation = self.navigation.generation;
        let current = self.current().to_owned();
        let size_sorted = self.settings.sort.column == Column::Size;

        while self.navigation.folder_sizes.active.len() < MAX_INFLIGHT {
            let entries = &self.list.entries;
            let visible = entries.visible();
            let range = self.layout.list.visible(visible.len(), self.list.scroll);
            let visible = &visible[range];
            let sizes = &mut self.navigation.folder_sizes;

            let mut candidate = visible
                .iter()
                .copied()
                .find(|&id| entries.needs_directory_size(id) && !sizes.is_active(id));

            if candidate.is_none()
                && size_sorted
                && let Some(next) = sizes.next
            {
                let found = entries
                    .indexed_from(next)
                    .find(|&(_, id)| entries.needs_directory_size(id) && !sizes.is_active(id));
                sizes.next = found.map(|(index, _)| index + 1);
                candidate = found.map(|(_, id)| id);
            }

            let Some(id) = candidate else {
                if sizes.active.is_empty() {
                    if sizes.settling_estimates && size_sorted {
                        self.navigation.size_settled = true;
                        sizes.settling_estimates = false;
                    }

                    self.queue_idle_lookahead();
                }

                return;
            };

            let Some(name) = entries.name(id) else {
                return;
            };

            sizes.cancel_lookahead();
            let path = current.join(name);
            let stop = Arc::new(AtomicBool::new(false));
            let request_id = sizes.next_id();

            if self.lanes.folder_size(FolderSizeRequest {
                generation,
                id: request_id,
                path,
                stop: stop.clone(),
                priority: FolderSizePriority::Foreground,
            }) {
                sizes.active.push(Scan {
                    generation,
                    request_id,
                    id,
                    stop,
                });
            } else {
                sizes.unavailable = true;
                return;
            }
        }

        // If all slots are full and the user scrolled to unmeasured visible folders,
        // cancel offscreen scans and immediately queue the newly visible ones.
        let entries = &self.list.entries;
        let visible = entries.visible();
        let range = self.layout.list.visible(visible.len(), self.list.scroll);
        let visible = &visible[range];
        let has_waiting_visible = visible.iter().copied().any(|id| {
            entries.needs_directory_size(id) && !self.navigation.folder_sizes.is_active(id)
        });

        if has_waiting_visible {
            let evicted = self.navigation.folder_sizes.evict_offscreen(visible);
            if !evicted.is_empty() {
                for id in evicted {
                    self.list.entries.clear_directory_size_progress(id);
                }

                self.queue_folder_size();
            }
        }
    }

    /// Repaints rows whose size is fading in and retires finished fades.
    fn damage_size_fades(&mut self, now: u64) {
        if self.list.size_fades.is_empty() {
            return;
        }

        let view = self.layout.list;
        let rows = self.list.entries.visible();
        let fades = &self.list.size_fades;

        for index in view.visible(rows.len(), self.list.scroll) {
            if fades.contains_key(&rows[index]) {
                let cell = view.cell(index, self.list.scroll);
                self.damage.add(cell.intersection(view.area()));
            }
        }

        self.list.advance_size_fades(now);
    }
}
