mod clipboard;
mod compress;
mod dialog;
mod extract;
mod names;

pub(super) use clipboard::wayland::WaylandClipboard;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
};

use files_ops::fileops::{Answer, Job, Kind, Notice, Progress, clipboard::Selection};

use stilra_app::ui::{Brush, Rect, text::Style};

use super::{App, bindings::Action, layout::Layout};
use dialog::Dialog;
pub(super) use extract::{ArchiveIntent, paint_archiver_hint};
use names::NameEdit;

const QUEUE_LIMIT: usize = 64;

struct Active {
    label: &'static str,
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
    compress: Option<compress::CompressEdit>,
    archive: extract::ArchiveUi,
    sheet: bool,
    progress_due: Option<u64>,
    close_due: Option<u64>,
}

impl Drop for Operations {
    fn drop(&mut self) {
        if let Some(active) = &self.active {
            active.progress.cancel();
        }
    }
}

impl App {
    pub(super) fn finish_operations_on_close(&mut self, now: u64) -> Option<u64> {
        self.ops.waiting.clear();

        if self.ops.paused.take().is_some() {
            self.ops.active = None;
        }

        let active = self.ops.active.as_ref()?;
        active.progress.cancel();
        let due = *self.ops.close_due.get_or_insert(now + 300_000_000);

        (now < due).then_some(due)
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
        let label = job.kind.label();
        self.ops.active = Some(Active {
            label,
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
                    error,
                    matches!(job.kind, Kind::Undo | Kind::Redo | Kind::Extract),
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

                if matches!(
                    job.kind,
                    Kind::Delete | Kind::EmptyTrash | Kind::Trash | Kind::Undo | Kind::Redo
                ) {
                    self.queue_places();
                }

                if job.kind == Kind::Extract {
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
        self.ops.sheet = self.input.keyboard_active;
        self.operation_damage();
    }

    fn resume_operation(&mut self, answer: Answer, all: Option<bool>) {
        if let Some(mut job) = self.ops.paused.take() {
            job.answer(answer, all);
            self.ops.dialog = None;
            self.ops.sheet = false;
            self.submit_operation(job);
            self.operation_damage();
        }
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
        self.damage.add(self.layout.list.area());
        self.damage.add(self.layout.footer);
    }

    pub(super) fn operation_deadline(&mut self, now: u64) -> Option<u64> {
        let archive =
            self.ops.active.as_ref().is_some_and(|active| {
                matches!(active.label, "extract" | "compress" | "empty-trash")
            });

        if !(self.ops.sheet || archive)
            || self.ops.visible_dialog().is_some()
            || self.ops.active.is_none()
        {
            self.ops.progress_due = None;
            return None;
        }

        if self.ops.progress_due.is_some_and(|due| now >= due) {
            if self.ops.sheet {
                self.damage.add(dialog::sheet(self.layout).bounds());
            }

            if archive {
                self.damage.add(self.layout.footer);
            }

            self.ops.progress_due = None;
        }

        Some(*self.ops.progress_due.get_or_insert(now + 100_000_000))
    }
}

impl Operations {
    fn visible_dialog(&self) -> Option<&Dialog> {
        self.confirmation.as_ref().or(self.dialog.as_ref())
    }

    pub fn cut_names(&self, path: &Path) -> Option<&HashSet<OsString>> {
        self.cut.get(path)
    }

    pub fn overlays_list(&self) -> bool {
        if self.compress.is_some() {
            return true;
        }

        self.sheet || self.name.is_some() || self.extract_overlay()
    }

    fn pill(&self, layout: Layout) -> Option<Rect> {
        self.active.as_ref()?;
        let footer = layout.footer;

        Some(Rect::new(
            footer.width / 2 - 84,
            footer.y + 3,
            168,
            footer.height - 6,
        ))
    }

    pub fn paint(&self, brush: &mut Brush, layout: Layout, scroll: i32) {
        self.paint_extract(brush, layout);

        if let Some(name) = &self.name {
            name.paint(brush, layout, scroll);
        }

        if let Some(pill) = self.pill(layout)
            && pill.intersects(brush.painter.clip())
            && let Some(active) = &self.active
        {
            let label = if matches!(active.label, "extract" | "compress") {
                compress::archive_pill(active)
            } else if active.label == "empty-trash" {
                use std::sync::atomic::Ordering::Relaxed;
                let done = active.progress.completed.load(Relaxed);
                let total = active.progress.total.load(Relaxed);

                if total == 0 {
                    "Scanning Trash…".into()
                } else {
                    format!("Emptying Trash · {done}/{total}")
                }
            } else {
                format!("{} · {} queued", active.label, self.waiting.len())
            };
            brush.painter.fill(pill, 8, brush.theme.soft);
            brush.caption(&label, Style::new(12, 550), pill, brush.theme.accent_text);
        }

        if self.sheet && layout.list.area().intersects(brush.painter.clip()) {
            self.paint_sheet(brush, layout);
        }

        self.paint_compress(brush, layout);
    }
}
