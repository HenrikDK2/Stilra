pub mod availability;
pub mod folder;
pub mod paint;
pub mod probe;

use std::{path::PathBuf, sync::atomic::Ordering};

use files_ops::fileops::{Progress, Stamp};
use stilra_app::ui::{TextEdit, interact::FocusRing};

use super::{Layout, Operations, Target};
pub use paint::{edit_buttons, pick_buttons};

pub enum ArchiveIntent {
    Open,
    Folder,
    Menu {
        at: (i32, i32),
        serial: u32,
        shift: bool,
    },
}

#[derive(Default)]
pub struct ArchiveUi {
    pub availability: availability::Availability,
    pub probe: Option<probe::PendingProbe>,
    pub edit: Option<DestinationEdit>,
}

pub struct DestinationEdit {
    pub source: PathBuf,
    pub stamp: Stamp,
    pub parent: PathBuf,
    pub name: TextEdit,
    /// Tab stops: name, Cancel, Browse, Extract.
    pub focus: FocusRing<4>,
}

impl ArchiveUi {
    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }

    pub fn text_edit(&mut self) -> Option<&mut TextEdit> {
        let edit = self.edit.as_mut()?;
        (edit.focus.stop() == 0).then_some(&mut edit.name)
    }
}

impl Operations {
    /// A focus ring is still fading; the dialog needs another frame.
    pub fn overlay_easing(&self, now: u64) -> bool {
        let extract = self.archive.edit.as_ref();

        self.compress_easing(now)
            || self.ring.moving(now)
            || extract.is_some_and(|edit| edit.focus.moving(now))
    }

    pub fn extract_target(&self, layout: Layout, x: i32, y: i32) -> Option<Target> {
        let picking = self.picking_folder() && !self.overlays_list();
        let index = if picking {
            pick_buttons(layout)
                .iter()
                .position(|button| button.contains(x, y))
        } else {
            self.archive.edit.as_ref()?;
            edit_buttons(layout)
                .iter()
                .position(|button| button.contains(x, y))
        };

        index.map(|index| Target::ExtractAction(picking, index))
    }
}

pub fn progress_text(progress: &Progress, compressing: bool) -> String {
    let files = progress.archive_files.load(Ordering::Relaxed);
    let done = progress.archive_done.load(Ordering::Relaxed);
    let total = progress.archive_total.load(Ordering::Relaxed);
    let bytes = progress.bytes.load(Ordering::Relaxed);
    let eta = progress.archive_eta.load(Ordering::Relaxed);

    if files == 0 {
        return if compressing {
            "Reading input…"
        } else {
            "Reading archive…"
        }
        .into();
    }

    let action = if compressing {
        "Compressing"
    } else {
        "Extracting"
    };
    if let Some(percent) = bytes.saturating_mul(100).checked_div(total) {
        format!("{action} · {done}/{files} entries · {percent}% · {eta}s left")
    } else {
        format!("{action} · {done}/{files} entries")
    }
}
