mod clipboard;
mod compress;
mod dialog;
mod extract;
mod field;
mod names;

pub(super) use clipboard::wayland::WaylandClipboard;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
    path::PathBuf,
    sync::Arc,
};

use files_ops::fileops::{Job, Kind, Notice, Progress, clipboard::Selection};

use stilra_app::ui::{Brush, widgets::Badge};

use super::{App, bindings::Action, layout::Layout};
use dialog::Dialog;
pub(super) use dialog::{Layer, Target};
pub(super) use extract::ArchiveIntent;
use names::NameEdit;

const QUEUE_LIMIT: usize = 64;
const PROGRESS_INTERVAL_NS: u64 = 100_000_000;
const CLOSE_WAIT_NS: u64 = 300_000_000;

struct Active {
    kind: Kind,
    progress: Arc<Progress>,
    total: usize,
}

/// UI-owned queue. Only the worker runs or mutates a submitted batch.
#[derive(Default)]
pub(super) struct Operations {
    clipboard_available: bool,
    cut: HashMap<PathBuf, HashSet<OsString>>,
    waiting: VecDeque<Option<Box<Job>>>,
    active: Option<Active>,
    paused: Option<Box<Job>>,
    dialog: Option<Dialog>,
    confirmation: Option<Dialog>,
    name: Option<NameEdit>,
    /// Name just created here; selected and revealed once the watch lists it.
    pub(super) created: Option<OsString>,
    compress: Option<compress::CompressEdit>,
    archive: extract::ArchiveUi,
    folder: Option<Box<extract::DestinationEdit>>,
    sheet: bool,
    /// Eased focus ring of the dialog's answer buttons.
    ring: stilra_app::ui::interact::FocusRing<8>,
    // Monotonic nanosecond deadlines.
    progress_due_ns: Option<u64>,
    close_due_ns: Option<u64>,
}

impl Drop for Operations {
    fn drop(&mut self) {
        if let Some(active) = &self.active {
            active.progress.force_cancel();
        }
    }
}

impl App {
    /// Cancel active work and return the monotonic nanosecond deadline for closing.
    pub(super) fn finish_operations_on_close(&mut self, now_ns: u64) -> Option<u64> {
        self.ops.waiting.clear();

        if self.ops.paused.take().is_some() {
            self.ops.active = None;
        }

        let active = self.ops.active.as_ref()?;
        active.progress.cancel();
        let due = *self.ops.close_due_ns.get_or_insert(now_ns + CLOSE_WAIT_NS);

        if now_ns >= due {
            active.progress.force_cancel();
        }
        (now_ns < due).then_some(due)
    }

    pub(super) fn operation_action(&mut self, action: Action) {
        match action {
            Action::ExtractTo => {
                if let Some((path, kind)) = self.list.cursor.and_then(|row| self.row_path(row))
                    && !kind.is_directory()
                    && !self.input.sidebar_focused
                {
                    self.probe_file_action(path, ArchiveIntent::Folder);
                }
            }
            Action::Copy | Action::Cut => {
                let paths = self.selected_paths();

                if !paths.is_empty() {
                    self.set_clipboard(Selection {
                        paths,
                        cut: action == Action::Cut,
                    });
                }
            }
            Action::Paste => self.paste_into(self.current().to_owned()),
            Action::Rename => self.begin_rename(),
            Action::NewFolder => self.begin_folder(),
            Action::NewFile => self.begin_file(),
            Action::Trash | Action::Delete => {
                let sources = self.selected_paths();

                if !sources.is_empty() {
                    if action == Action::Delete || files_ops::places::in_trash(self.current()) {
                        self.ops.confirmation = Some(Dialog::delete(sources));
                        self.ops.sheet = true;
                        self.operation_damage();
                    } else {
                        self.enqueue(Job::new(Kind::Trash, sources, None));
                    }
                }
            }
            Action::Restore => {
                let sources = self.selected_paths();

                if !sources.is_empty() && files_ops::places::in_trash(self.current()) {
                    self.enqueue(Job::new(Kind::Restore, sources, None));
                }
            }
            Action::Undo | Action::Redo => {
                let kind = if action == Action::Undo {
                    Kind::Undo
                } else {
                    Kind::Redo
                };
                self.enqueue(Job::new(kind, Vec::new(), None));
            }
            _ => {}
        }
    }

    /// Files dropped on Trash move there; ones already in Trash ask to be deleted.
    pub(super) fn trash_dropped(&mut self, paths: Vec<PathBuf>) -> bool {
        let (trashed, others): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|path| files_ops::places::in_trash(path));

        if !others.is_empty() {
            return self.enqueue(Job::new(Kind::Trash, others, None));
        }

        if trashed.is_empty() {
            return false;
        }

        self.ops.confirmation = Some(Dialog::delete(trashed));
        self.ops.sheet = true;
        self.operation_damage();

        true
    }

    pub(super) fn selected_paths(&self) -> Vec<PathBuf> {
        if self.input.sidebar_focused {
            return Vec::new();
        }

        let entries = &self.list.entries;

        entries
            .visible()
            .iter()
            .copied()
            .filter(|&id| entries.selected(id))
            .filter_map(|id| entries.name(id))
            .map(|name| self.current().join(name))
            .collect()
    }

    fn enqueue(&mut self, job: Job) -> bool {
        if self.ops.waiting.len() == QUEUE_LIMIT {
            self.report("Operations queue is full".into());
            return false;
        }

        self.status.clear();
        self.ops.waiting.push_back(Some(Box::new(job)));
        self.start_operation();
        self.damage.add(self.layout.footer);

        true
    }

    fn start_operation(&mut self) {
        if self.ops.active.is_none()
            && self.ops.waiting.front().is_some_and(Option::is_some)
            && let Some(Some(job)) = self.ops.waiting.pop_front()
        {
            self.trace
                .emit(format_args!("files-op-start kind={}", job.kind.label()));
            self.submit_operation(job);
        }
    }

    fn submit_operation(&mut self, job: Box<Job>) {
        self.ops.active = Some(Active {
            kind: job.kind,
            progress: job.progress.clone(),
            total: job.total,
        });

        if !self.lanes.operation(job) {
            self.ops.active = None;
            self.report("Could not submit file operation".into());
            self.start_operation();
        }
    }

    pub(super) fn operation_reply(&mut self, job: Box<Job>, notice: Notice) {
        match notice {
            Notice::ConfirmExtract => self.ops.dialog = Some(Dialog::large_extract()),
            Notice::Conflict(details) => {
                self.trace.emit(format_args!("files-op-conflict"));
                self.ops.dialog = Some(Dialog::conflict(details));
            }
            Notice::Error(error) => {
                self.trace.emit(format_args!("files-op-error {error}"));
                self.report(format!("Could not {}: {error}", job.kind.label()));
                self.ops.dialog = Some(Dialog::error(
                    job.kind,
                    error,
                    matches!(job.kind, Kind::Undo | Kind::Redo | Kind::Extract),
                    job.can_elevate().then_some(job.kind),
                ));
            }
            Notice::Done(status) => {
                self.trace.emit(format_args!(
                    "files-op-done kind={} status={status}",
                    job.kind.label()
                ));
                self.ops.active = None;
                self.ops.dialog = None;
                self.space_after_change();

                if job.affects_trash() {
                    self.queue_places();
                }

                if job.kind == Kind::Extract {
                    if let Some(message) = job.archive_warning {
                        self.report(message);
                    }
                    self.report_skipped_extract(&job.progress);
                }

                self.start_operation();
                self.ops.sheet &= self.ops.active.is_some() || self.ops.confirmation.is_some();
                self.operation_damage();
                return;
            }
        }

        if let Some(active) = self.ops.active.as_mut() {
            active.total = job.total;
        }

        self.ops.paused = Some(job);
        self.ops.sheet = self.input.keyboard_active && !self.network.open();
        self.operation_damage();
    }

    pub(super) fn blur_operation_sheet(&mut self) {
        // A popup can release keyboard focus after opening a confirmation.
        if self.ops.confirmation.is_none() {
            self.hide_operation_sheet();
        }
    }

    fn hide_operation_sheet(&mut self) {
        if self.ops.sheet {
            self.ops.sheet = false;
            self.ops.confirmation = None;
            self.operation_damage();
        }
    }

    fn operation_damage(&mut self) {
        if self.ops.visible_dialog().is_none() {
            self.ops.ring = Default::default();
        }

        self.damage.add(self.layout.full);
    }

    /// Refresh due progress and return the next monotonic nanosecond deadline.
    pub(super) fn operation_deadline(&mut self, now_ns: u64) -> Option<u64> {
        let archive = matches!(
            self.ops.active.as_ref().map(|active| active.kind),
            Some(Kind::Extract | Kind::Compress | Kind::EmptyTrash)
        );

        if !(self.ops.sheet || archive)
            || self.ops.visible_dialog().is_some()
            || self.ops.active.is_none()
        {
            self.ops.progress_due_ns = None;
            return None;
        }

        if self.ops.progress_due_ns.is_some_and(|due| now_ns >= due) {
            if self.ops.sheet {
                self.damage.add(dialog::sheet(self.layout));
            }

            if archive {
                self.damage.add(self.layout.footer);
            }

            self.ops.progress_due_ns = None;
        }

        let next_ns = now_ns + PROGRESS_INTERVAL_NS;

        Some(*self.ops.progress_due_ns.get_or_insert(next_ns))
    }
}

impl Operations {
    fn visible_dialog(&self) -> Option<&Dialog> {
        self.confirmation.as_ref().or(self.dialog.as_ref())
    }

    pub fn paint(
        &self,
        brush: &mut Brush,
        layout: Layout,
        scroll: i32,
        separate_dialog: bool,
        tint: &impl Fn(Target) -> f32,
    ) {
        self.paint_folder_pick(brush, layout, tint);

        if let Some(name) = &self.name {
            name.paint(brush, layout, scroll);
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
