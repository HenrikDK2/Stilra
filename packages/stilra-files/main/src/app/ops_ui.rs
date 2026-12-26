mod clipboard;
mod compress;
mod dialog;
mod extract;
mod field;
mod names;
mod queue;
mod trash_drop;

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

pub(super) struct Creation {
    pub path: PathBuf,
    pub progress: Arc<Progress>,
    pub completed: bool,
}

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
    waiting: VecDeque<queue::Waiting>,
    active: Option<Active>,
    paused: Option<Box<Job>>,
    dialog: Option<Dialog>,
    confirmation: Option<Dialog>,
    delete_request: u64,
    name: Option<NameEdit>,
    /// Name just created here; selected and revealed once the watch lists it.
    pub(super) created: Option<Creation>,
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

impl App {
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
                        token: None,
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
                        self.confirm_delete(sources);
                    } else {
                        self.enqueue(Job::new(Kind::Trash, sources, None));
                    }
                }
            }
            Action::Restore => self.restore_selected(),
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

    pub(super) fn operation_reply(&mut self, job: Box<Job>, notice: Notice) {
        match notice {
            Notice::ConfirmExtract => self.ops.dialog = Some(Dialog::large_extract()),
            Notice::Conflict(details) => {
                self.trace.emit(format_args!("files-op-conflict"));
                self.ops.dialog = Some(Dialog::conflict(details));
            }
            Notice::Error(error) => {
                if self
                    .ops
                    .created
                    .as_ref()
                    .is_some_and(|created| Arc::ptr_eq(&created.progress, &job.progress))
                {
                    self.ops.created = None;
                }
                let source = job.failed_source.as_deref();
                self.trace.emit(format_args!("files-op-error {error}"));
                self.report(format!("Could not {}: {error}", job.kind.label()));
                let mut dialog = Dialog::error(
                    job.kind,
                    source,
                    error,
                    matches!(job.kind, Kind::Undo | Kind::Redo | Kind::Extract),
                    job.can_elevate().then_some(job.kind),
                );
                if let Some(line) = job.left_unshared() {
                    self.trace.emit(format_args!("files-op-unshared {line}"));
                    dialog.add_to_summary(line);
                    self.schedule_mount_refresh();
                }
                self.ops.dialog = Some(dialog);
            }
            Notice::Done(status) => {
                if let Some(created) = self
                    .ops
                    .created
                    .as_mut()
                    .filter(|created| Arc::ptr_eq(&created.progress, &job.progress))
                {
                    if status == "ok" && job.completed == job.total {
                        created.completed = true;
                        self.select_created();
                    } else {
                        self.ops.created = None;
                    }
                }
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

                if job.ended_sharing() {
                    self.schedule_mount_refresh();
                }
                if let Some(line) = job.sharing_summary() {
                    self.report(line);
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
        self.show_operation_question();
    }

    /// Opens the popup of a paused operation, whichever window has the keyboard: a context
    /// menu or password prompt often still holds it. The network dialog lies on top, so a
    /// question waits until that closes.
    pub(super) fn show_operation_question(&mut self) {
        if self.ops.paused.is_some() {
            self.ops.sheet = !self.network.open();
            self.operation_damage();
        }
    }

    /// Losing the keyboard closes the progress popup. A question stays until it is answered.
    pub(super) fn blur_operation_sheet(&mut self) {
        if self.ops.visible_dialog().is_none() {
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
        (scroll, entries): (i32, &files_core::Entries),
        separate_dialog: bool,
        tint: &impl Fn(Target) -> f32,
    ) {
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
