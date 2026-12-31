pub mod compress;
pub mod creation;
pub mod dialog;
pub mod extract;
pub mod names;
pub mod queue;
pub mod trash_drop;

pub use files_dialogs::{
    ArchiveIntent, CLOSE_WAIT_NS, Creation, Dialog, Layer, Operations, PROGRESS_INTERVAL_NS,
    QUEUE_LIMIT, Target, Waiting,
};

use files_app_state::{App, Host};
use files_menu::bindings::Action;
use files_ops::fileops::{Job, Kind, Notice, clipboard::Selection};

use self::{
    creation::CreationImpl,
    extract::{ExtractImpl, probe::ExtractProbeImpl},
    names::NamesImpl,
    queue::QueueImpl,
    trash_drop::TrashDropImpl,
};

pub trait OpsUiImpl {
    fn operation_action(&mut self, action: Action);
    fn operation_reply(&mut self, job: Box<Job>, notice: Notice);
    fn show_operation_question(&mut self);
    fn blur_operation_sheet(&mut self);
    fn hide_operation_sheet(&mut self);
    fn operation_deadline(&mut self, now_ns: u64) -> Option<u64>;
    fn operation_damage(&mut self);
}

impl<D: Host> OpsUiImpl for App<D> {
    fn operation_action(&mut self, action: Action) {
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
                    if action == Action::Delete {
                        self.confirm_delete(sources);
                    } else {
                        let (trashed, ordinary): (Vec<_>, Vec<_>) = sources
                            .into_iter()
                            .partition(|path| files_ops::places::in_trash(path));
                        if !ordinary.is_empty() {
                            self.enqueue(Job::new(Kind::Trash, ordinary, None));
                        }
                        if !trashed.is_empty() {
                            self.confirm_delete(trashed);
                        }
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

    fn operation_reply(&mut self, job: Box<Job>, notice: Notice) {
        match notice {
            Notice::ConfirmExtract => self.ops.dialog = Some(Dialog::large_extract()),
            Notice::Conflict(details) => {
                self.trace.emit(format_args!("files-op-conflict"));
                self.ops.dialog = Some(Dialog::conflict(details));
            }
            Notice::Error(error) => {
                self.settle_creation(&job, false);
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
                self.settle_creation(&job, status == "ok" && job.completed == job.total);
                self.trace.emit(format_args!(
                    "files-op-done kind={} status={status}",
                    job.kind.label()
                ));
                self.ops.active = None;
                self.ops.dialog = None;
                self.space_after_change();
                if self.search.active() {
                    self.start_path_search(true);
                }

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

    fn show_operation_question(&mut self) {
        if self.ops.paused.is_some() {
            self.ops.sheet = !self.network.open();
            self.operation_damage();
        }
    }

    fn blur_operation_sheet(&mut self) {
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

    fn operation_deadline(&mut self, now_ns: u64) -> Option<u64> {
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
                self.damage.add(files_dialogs::dialog::sheet(self.layout));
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
