//! File operation dialogs: confirmations, conflict/error sheets, compress, extract, and inline rename.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod compress;
mod creation;
pub mod dialog;
pub mod extract;
pub mod field;
pub mod flash;
pub mod grid;
pub mod layout;
pub mod names;
mod queue;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
    path::PathBuf,
    sync::Arc,
};

use files_ops::fileops::{Job, Kind, Progress};
use stilra_app::ui::{Brush, widgets::Badge};

pub use dialog::{Dialog, Layer, Overlay, Target};
pub use extract::ArchiveIntent;
pub use layout::Layout;
pub use names::NameEdit;

pub const QUEUE_LIMIT: usize = 64;
pub const PROGRESS_INTERVAL_NS: u64 = 100_000_000;
pub const CLOSE_WAIT_NS: u64 = 300_000_000;

/// The listing behind the dialogs: where it is scrolled and which rows it holds.
#[derive(Clone, Copy)]
pub struct PaintedListing<'a> {
    pub scroll: i32,
    pub entries: &'a files_core::Entries,
}

pub struct Creation {
    pub path: PathBuf,
    pub progress: Arc<Progress>,
    pub completed: bool,
}

pub struct Active {
    pub kind: Kind,
    pub progress: Arc<Progress>,
    pub total: usize,
}

pub enum Waiting {
    Paste(u64),
    Job(Box<Job>),
}

/// UI-owned queue and active dialog/overlay state. Only the worker runs or mutates a submitted batch.
#[derive(Default)]
pub struct Operations {
    pub clipboard_available: bool,
    pub cut: HashMap<PathBuf, HashSet<OsString>>,
    pub waiting: VecDeque<Waiting>,
    pub active: Option<Active>,
    pub paused: Option<Box<Job>>,
    pub dialog: Option<Dialog>,
    pub confirmation: Option<Dialog>,
    pub delete_request: u64,
    pub name: Option<NameEdit>,
    /// Name just created here; selected and revealed once the watch lists it.
    pub created: Option<Creation>,
    pub compress: Option<compress::CompressEdit>,
    pub archive: extract::ArchiveUi,
    pub folder: Option<Box<extract::DestinationEdit>>,
    pub sheet: bool,
    /// Eased focus ring of the dialog's answer buttons.
    pub ring: stilra_app::ui::interact::FocusRing<8>,
    // Monotonic nanosecond deadlines.
    pub progress_due_ns: Option<u64>,
    pub close_due_ns: Option<u64>,
}

impl Drop for Operations {
    fn drop(&mut self) {
        if let Some(active) = &self.active {
            active.progress.force_cancel();
        }
    }
}

impl Operations {
    pub fn cut_paths(&self) -> &HashMap<PathBuf, HashSet<OsString>> {
        &self.cut
    }

    pub fn visible_dialog(&self) -> Option<&Dialog> {
        self.confirmation.as_ref().or(self.dialog.as_ref())
    }

    pub fn resolve_paste(&mut self, ticket: u64, job: Option<Box<Job>>) -> bool {
        let Some(index) = self
            .waiting
            .iter()
            .position(|entry| matches!(entry, Waiting::Paste(id) if *id == ticket))
        else {
            return false;
        };

        if let Some(job) = job {
            self.waiting[index] = Waiting::Job(job);
        } else {
            self.waiting.remove(index);
        }
        true
    }

    pub fn next_job(&mut self) -> Option<Box<Job>> {
        if matches!(self.waiting.front(), Some(Waiting::Job(_)))
            && let Some(Waiting::Job(job)) = self.waiting.pop_front()
        {
            Some(job)
        } else {
            None
        }
    }

    pub fn paint(
        &self,
        brush: &mut Brush,
        layout: Layout,
        listing: PaintedListing<'_>,
        separate_dialog: bool,
        tint: &impl Fn(Target) -> f32,
    ) {
        let PaintedListing { scroll, entries } = listing;
        self.paint_folder_pick(brush, layout, tint);

        if let Some(name) = &self.name {
            name.paint(brush, layout, scroll, name.row(entries));
        }

        if let Some(pill) = self.pill(layout)
            && pill.intersects(brush.painter.clip())
            && let Some(active) = &self.active
        {
            let label = if matches!(active.kind, Kind::Extract | Kind::Compress) {
                compress::archive_pill(active)
            } else if active.kind == Kind::EmptyTrash {
                use std::sync::atomic::Ordering::Relaxed;
                let done = active.progress.completed.load(Relaxed);
                let total = active.progress.total.load(Relaxed);

                if total == 0 {
                    "Scanning Trash…".into()
                } else {
                    format!("Emptying Trash · {done}/{total}")
                }
            } else {
                format!("{} · {} queued", active.kind.label(), self.waiting.len())
            };
            Badge::status(pill, &label)
                .tint(
                    brush
                        .theme
                        .soft
                        .lerp(brush.theme.text1, tint(Target::Pill) * 0.12),
                    brush.theme.accent_text,
                )
                .paint(brush);
        }

        if self.sheet && layout.full.intersects(brush.painter.clip()) {
            self.paint_sheet(brush, layout, separate_dialog, tint);
        }
    }
}
