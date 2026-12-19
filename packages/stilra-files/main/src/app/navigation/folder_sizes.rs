use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use files_core::{Column, EntryId};

use super::App;

struct Scan {
    id: EntryId,
    stop: Arc<AtomicBool>,
}

pub(in crate::app) struct FolderSizes {
    active: Option<Scan>,
    next: Option<usize>,
    unavailable: bool,
}

impl Default for FolderSizes {
    fn default() -> Self {
        Self {
            active: None,
            next: Some(0),
            unavailable: false,
        }
    }
}

impl FolderSizes {
    pub fn cancel(&self) {
        if let Some(scan) = &self.active {
            scan.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn rewind(&mut self) {
        self.next = Some(0);
    }

    pub fn invalidate(&mut self, id: Option<EntryId>) {
        self.rewind();

        if id.is_none() || self.active.as_ref().is_some_and(|scan| Some(scan.id) == id) {
            self.cancel();
        }
    }
}

impl Drop for FolderSizes {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl App {
    pub(in crate::app) fn queue_folder_size(&mut self) {
        let sizes = &mut self.navigation.folder_sizes;

        if sizes.unavailable
            || self.navigation.pending.is_some()
            || self.navigation.rescan
            || self.window.closed
            || self.settings.grid.active
            || self.picker.is_some()
        {
            return;
        }

        let entries = &self.list.entries;
        let visible = entries.visible();
        let range = self.layout.list.visible(visible.len(), self.list.scroll);
        let visible = &visible[range];
        let mut candidate = visible
            .iter()
            .copied()
            .find(|&id| entries.needs_directory_size(id));

        if let Some(scan) = &sizes.active {
            if candidate.is_some() && !visible.contains(&scan.id) {
                sizes.invalidate(None);
            }

            return;
        }

        if candidate.is_none()
            && self.settings.sort.column == Column::Size
            && let Some(next) = sizes.next
        {
            let next = entries
                .indexed_from(next)
                .find(|&(_, id)| entries.needs_directory_size(id));
            sizes.next = next.map(|(index, _)| index + 1);
            candidate = next.map(|(_, id)| id);
        }

        let Some(id) = candidate else {
            return;
        };

        let Some(name) = entries.name(id) else {
            return;
        };

        let path = self.current().join(name);
        let stop = Arc::new(AtomicBool::new(false));
        let sizes = &mut self.navigation.folder_sizes;

        if self.lanes.folder_size(path, stop.clone()) {
            sizes.active = Some(Scan { id, stop });
        } else {
            sizes.unavailable = true;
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

    pub(in crate::app) fn folder_sized(&mut self, bytes: Option<u64>) {
        let Some(scan) = self.navigation.folder_sizes.active.take() else {
            return;
        };

        if scan.stop.load(Ordering::Relaxed) {
            return;
        }

        let blank = self.list.entries.size(scan.id).is_none();

        let movement = if self.navigation.size_settled {
            self.list
                .entries
                .set_directory_size_in_place(scan.id, bytes);
            None
        } else {
            self.list.entries.set_directory_size(scan.id, bytes)
        };

        if blank && bytes.is_none() {
            return;
        }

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

        if let Some(viewport) = &mut self.window.viewport {
            viewport.invalidate();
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
