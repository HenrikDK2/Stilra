#[cfg(test)]
mod tests;

use std::path::PathBuf;

use stilra_app::{
    DragIcon,
    wl::wayland_client::protocol::{
        wl_data_device_manager::DndAction, wl_data_source::WlDataSource,
    },
};

pub struct Press {
    pub at: (i32, i32),
    pub serial: u32,
    pub entry: files_core::EntryId,
    pub generation: u64,
    pub click_on_release: bool,
}

pub struct ActiveDrag {
    pub source: WlDataSource,
    pub paths: Vec<PathBuf>,
    /// The one folder dragged, which a drop on a Bookmarks edge pins.
    pub folder: Option<PathBuf>,
    pub device: Option<files_ops::lanes::Device>,
    pub icon: DragIcon,
    pub action: DndAction,
    pub accepted: bool,
    /// Escape pressed: no target accepts the rest of this drag, so releasing drops nowhere.
    pub escaped: bool,
    /// Pointer input is back on this window: the drag has ended, Escape is no longer its.
    pub dropped: bool,
}

impl Press {
    pub fn release_row(
        &self,
        generation: u64,
        hit_row: Option<usize>,
        entries: &files_core::Entries,
    ) -> Option<usize> {
        if !self.click_on_release || self.generation != generation {
            return None;
        }
        let row = hit_row?;
        (entries.visible().get(row) == Some(&self.entry)).then_some(row)
    }

    pub fn drag_row(&self, generation: u64, entries: &files_core::Entries) -> Option<usize> {
        if self.generation != generation {
            return None;
        }
        entries.visible().iter().position(|&id| id == self.entry)
    }
}
