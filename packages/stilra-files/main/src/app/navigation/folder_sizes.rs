use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use files_core::{Column, EntryId};
use files_ops::folder_size::{FolderSizeReply, FolderSizeRequest};

use super::App;

#[cfg(test)]
mod tests;

/// Maximum folder scans kept in flight concurrently for the active listing.
const MAX_INFLIGHT: usize = 8;

struct Scan {
    generation: u64,
    request_id: u32,
    id: EntryId,
    stop: Arc<AtomicBool>,
}

pub(in crate::app) struct FolderSizes {
    active: Vec<Scan>,
    next_request_id: u32,
    next: Option<usize>,
    unavailable: bool,
    pub(super) settling_estimates: bool,
}

impl Default for FolderSizes {
    fn default() -> Self {
        Self {
            active: Vec::new(),
            next_request_id: 1,
            next: Some(0),
            unavailable: false,
            settling_estimates: false,
        }
    }
}

impl FolderSizes {
    pub fn cancel(&self) {
        for scan in &self.active {
            scan.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn rewind(&mut self) {
        self.next = Some(0);
    }

    pub fn invalidate(&mut self, id: Option<EntryId>) {
        self.rewind();

        if let Some(target) = id {
            for scan in &self.active {
                if scan.id == target {
                    scan.stop.store(true, Ordering::Relaxed);
                }
            }

            self.active.retain(|scan| scan.id != target);
        } else {
            self.cancel();
            self.active.clear();
        }
    }

    fn is_active(&self, id: EntryId) -> bool {
        self.active.iter().any(|scan| scan.id == id)
    }

    fn next_id(&mut self) -> u32 {
        let id = self.next_request_id;
        self.next_request_id = self.next_request_id.wrapping_add(1).max(1);
        id
    }

    /// Cancels offscreen scans and rewinds the background cursor when any scan is evicted
    /// so `Column::Size` mode re-measures evicted folders instead of settling prematurely.
    fn evict_offscreen(&mut self, visible: &[EntryId]) -> bool {
        let before = self.active.len();

        self.active.retain(|scan| {
            let keep = visible.contains(&scan.id);
            if !keep {
                scan.stop.store(true, Ordering::Relaxed);
            }
            keep
        });

        let evicted = self.active.len() < before;
        if evicted {
            self.rewind();
        }

        evicted
    }

    fn take_active(&mut self, generation: u64, request_id: u32) -> Option<Scan> {
        let pos = self
            .active
            .iter()
            .position(|scan| scan.generation == generation && scan.request_id == request_id)?;

        Some(self.active.remove(pos))
    }
}

impl Drop for FolderSizes {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl App {
    pub(in crate::app) fn queue_folder_size(&mut self) {
        if self.search.active()
            || self.navigation.folder_sizes.unavailable
            || self.navigation.pending.is_some()
            || self.navigation.rescan
            || self.window.closed
            || (self.settings.grid.active && self.settings.sort.column != Column::Size)
            || self.picker.is_some()
        {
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
                if sizes.active.is_empty() && sizes.settling_estimates && size_sorted {
                    self.navigation.size_settled = true;
                    sizes.settling_estimates = false;
                }
                return;
            };

            let Some(name) = entries.name(id) else {
                return;
            };

            let path = current.join(name);
            let stop = Arc::new(AtomicBool::new(false));
            let request_id = sizes.next_id();

            if self.lanes.folder_size(FolderSizeRequest {
                generation,
                id: request_id,
                path,
                stop: stop.clone(),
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

        if has_waiting_visible && self.navigation.folder_sizes.evict_offscreen(visible) {
            self.queue_folder_size();
        }
    }

    /// Repaints rows whose size is fading in and retires finished fades.
    pub(in crate::app) fn damage_size_fades(&mut self, now: u64) {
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

    pub(in crate::app) fn folder_sized(&mut self, reply: FolderSizeReply) {
        if reply.generation != self.navigation.generation {
            return;
        }

        let Some(scan) = self
            .navigation
            .folder_sizes
            .take_active(reply.generation, reply.id)
        else {
            return;
        };

        if scan.stop.load(Ordering::Relaxed) {
            return;
        }

        if let Some(bytes) = reply.bytes {
            if !reply.subtrees.is_empty() {
                self.navigation
                    .size_cache
                    .remember_subtrees(&reply.subtrees);
            }

            let current = self.navigation.history.path().to_owned();

            if let Some(name) = self.list.entries.name(scan.id) {
                let modified = reply
                    .modified
                    .or_else(|| self.list.entries.modified(scan.id));
                self.navigation
                    .size_cache
                    .remember_one(&current, name, bytes, modified);
            }
        }

        let Some((blank, movement)) = record_measurement(
            &mut self.list.entries,
            scan.id,
            reply.bytes,
            self.navigation.size_settled,
            || {
                if let Some(viewport) = &mut self.window.viewport {
                    viewport.invalidate();
                }
            },
        ) else {
            return;
        };

        let rows = self.list.entries.visible();
        let visible = self.layout.list.visible(rows.len(), self.list.scroll);

        if blank
            && rows[visible.clone()].contains(&scan.id)
            && let Some(now) = self.animation_time()
        {
            self.list.size_fades.insert(scan.id, now);
        }

        if let Some((from, to)) = movement {
            self.list.cursor = self.list.cursor.map(|row| moved_row(row, from, to));
            self.list.anchor = self.list.anchor.map(|row| moved_row(row, from, to));

            if from.max(to) < visible.start || from.min(to) >= visible.end {
                return;
            }

            self.list.hovered = None;
            self.list.click = None;
            self.thumbnails.replan();
            self.drop_layout_changed();
            self.damage.add(self.layout.list.area());
        } else {
            let Some(index) = visible.into_iter().find(|&index| rows[index] == scan.id) else {
                return;
            };

            let row = self.layout.list.cell(index, self.list.scroll);
            self.damage.add(row.intersection(self.layout.list.area()));
        }
    }
}

fn moved_row(row: usize, from: usize, to: usize) -> usize {
    if row == from {
        to
    } else if from < row && row <= to {
        row - 1
    } else if to <= row && row < from {
        row + 1
    } else {
        row
    }
}

type Movement = Option<(usize, usize)>;

fn record_measurement(
    entries: &mut files_core::Entries,
    id: EntryId,
    bytes: Option<u64>,
    settled: bool,
    invalidate: impl FnOnce(),
) -> Option<(bool, Movement)> {
    let blank = entries.size(id).is_none();
    let movement = if settled {
        entries.set_directory_size_in_place(id, bytes);
        None
    } else {
        entries.set_directory_size(id, bytes)
    };

    if blank && bytes.is_none() {
        return None;
    }

    invalidate();
    Some((blank, movement))
}
