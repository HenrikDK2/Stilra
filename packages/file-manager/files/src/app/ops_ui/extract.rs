mod keys;
mod paint;

use std::{
    path::{Component, PathBuf},
    sync::atomic::Ordering,
};

use files_ops::{
    extract::Placement,
    fileops::{Job, Progress, Stamp},
    lanes::Priority,
    loader::{FileAction, Task},
};

use stilra_app::ui::{TextEdit, interact::FocusRing};

use stilra_sys::time::monotonic_ns;

use super::{
    super::{
        layout::Layout,
        menu::{MenuKind, commands::ExtractAction},
    },
    App, Operations,
};

pub(super) use paint::{edit_buttons, pick_buttons};

pub(in crate::app) enum ArchiveIntent {
    Open,
    Folder,
    Menu((i32, i32), u32),
}

#[derive(Default)]
pub(super) struct ArchiveUi {
    available: bool,
    probe: Option<(u64, PathBuf, ArchiveIntent)>,
    edit: Option<DestinationEdit>,
}

struct DestinationEdit {
    source: PathBuf,
    stamp: Stamp,
    parent: PathBuf,
    name: TextEdit,
    browsing: bool,
    /// Tab stops: name, Cancel, Browse, Extract.
    focus: FocusRing<4>,
}

impl ArchiveUi {
    pub(super) fn editing(&self) -> bool {
        self.edit.is_some()
    }

    pub(super) fn text_edit(&mut self) -> Option<&mut TextEdit> {
        self.edit
            .as_mut()
            .filter(|edit| !edit.browsing)
            .map(|edit| &mut edit.name)
    }
}

impl App {
    pub(super) fn report_skipped_extract(&mut self, progress: &Progress) {
        let paths = std::mem::take(&mut *progress.archive_skipped.lock().unwrap());

        if let Some(first) = paths.first() {
            for path in &paths {
                self.trace
                    .emit(format_args!("files-extract-skipped {}", path.display()));
            }

            self.report(format!(
                "Skipped {} unsafe archive entries, including {}",
                paths.len(),
                first.display()
            ));
        }
    }

    pub(in crate::app) fn lookup_archiver(&mut self) {
        self.ops.archive.available = false;

        if let Some(program) = self.settings.archiver.first() {
            self.lanes
                .load(0, None, Priority::Visible, Task::Archiver(program.clone()));
        }
    }

    pub(in crate::app) fn archiver_available(&self) -> bool {
        self.ops.archive.available
    }

    pub(in crate::app) fn archiver_reply(&mut self, command: String, found: bool) {
        if self.settings.archiver.first() == Some(&command) {
            self.ops.archive.available = found;

            if found {
                self.trace.archiver_ready();
            }

            let state = if found { "ok" } else { "missing" };
            self.trace.emit(format_args!("files-archiver {state}"));
        }
    }

    pub(in crate::app) fn probe_file_action(&mut self, path: PathBuf, intent: ArchiveIntent) {
        let generation = self.navigation.generation;

        if self.lanes.load(
            generation,
            self.mounts.device(&path),
            Priority::Visible,
            Task::FileAction {
                path: path.clone(),
                archive_only: matches!(intent, ArchiveIntent::Folder),
            },
        ) {
            self.ops.archive.probe = Some((generation, path, intent));
        }
    }

    pub(in crate::app) fn file_action_reply(
        &mut self,
        token: u64,
        path: PathBuf,
        action: FileAction,
    ) {
        if token != self.navigation.generation
            || !self
                .ops
                .archive
                .probe
                .as_ref()
                .is_some_and(|(generation, pending, intent)| {
                    *generation == token
                        && *pending == path
                        && matches!(intent, ArchiveIntent::Folder)
                            == matches!(action, FileAction::ArchiveOnly(_))
                })
        {
            return;
        }

        let (_, _, intent) = self.ops.archive.probe.take().expect("matching probe");

        match (intent, action) {
            (ArchiveIntent::Open, FileAction::Run) => self.run_file(&path),
            (ArchiveIntent::Open, FileAction::Extract(_) | FileAction::OpenWith) => {
                self.open_with_default(path, action)
            }
            (ArchiveIntent::Folder, FileAction::ArchiveOnly(Some(stamp))) => {
                self.begin_extract(path, ExtractAction::ChooseFolder(stamp));
            }
            (ArchiveIntent::Menu(at, serial), action) => {
                let enabled = self.ops.archive.available;

                let kind = if let FileAction::Extract(stamp) = action {
                    self.trace
                        .emit(format_args!("files-archive-menu enabled={enabled}"));

                    if !enabled {
                        self.trace.emit(format_args!(
                            "files-archiver-missing Install libarchive (bsdtar)"
                        ));
                    }

                    MenuKind::archive(serial, enabled.then_some(stamp))
                } else {
                    MenuKind::context(serial, matches!(action, FileAction::Run))
                };
                self.show_menu(kind, at, Some(path));
            }
            _ => {}
        }
    }

    pub(in crate::app) fn begin_extract(&mut self, source: PathBuf, to: ExtractAction) {
        if !self.ops.archive.available {
            self.report("Install libarchive (bsdtar)".into());
            return;
        }

        if let ExtractAction::TrashArchive(stamp) = to {
            self.enqueue(Job::extract_and_trash(
                source,
                self.settings.archiver.clone(),
                self.settings.extract_here,
                stamp,
            ));
        } else if let ExtractAction::ChooseFolder(stamp) = to {
            let name = stilra_os::archive::stem(&source)
                .to_string_lossy()
                .into_owned();
            let end = name.len();
            let parent = source.parent().unwrap_or(self.current()).to_owned();
            self.ops.archive.edit = Some(DestinationEdit {
                source,
                stamp,
                parent,
                name: TextEdit::new(name, end),
                browsing: false,
                focus: FocusRing::new(0),
            });
            self.trace.emit(format_args!("files-extract-destination"));
            self.operation_damage();
        } else if let ExtractAction::Here(stamp) = to {
            self.extract_job(source, Placement::Here(self.settings.extract_here), stamp);
        }
    }

    fn extract_job(&mut self, source: PathBuf, placement: Placement, stamp: Stamp) {
        self.enqueue(Job::extract(
            source,
            self.settings.archiver.clone(),
            placement,
            stamp,
        ));
    }

    fn edit_decision(&mut self, index: usize) {
        if index == 0 {
            self.ops.archive.edit = None;
        } else if index == 1 {
            self.ops
                .archive
                .edit
                .as_mut()
                .expect("destination editor")
                .browsing = true;
            self.apply_filter();
            self.invalidate();
        } else {
            let edit = self.ops.archive.edit.as_ref().expect("destination editor");
            let name = edit.name.value();
            let mut parts = std::path::Path::new(name).components();

            let valid = matches!(parts.next(), Some(Component::Normal(part)) if part == name)
                && parts.next().is_none();

            if !valid {
                self.report("Enter a folder name".into());
                return;
            }

            let edit = self.ops.archive.edit.take().expect("destination editor");
            self.extract_job(
                edit.source,
                Placement::Folder(edit.parent.join(edit.name.value())),
                edit.stamp,
            );
        }

        self.operation_damage();
    }

    fn finish_folder_pick(&mut self, accept: bool) -> bool {
        let current = self.current().to_owned();
        let edit = self.ops.archive.edit.as_mut().expect("folder picker");
        edit.browsing = false;

        if accept {
            edit.parent = current;
        }

        self.apply_filter();
        self.invalidate();

        true
    }

    pub(super) fn extract_click(&mut self, x: i32, y: i32) -> bool {
        let Some(edit) = &self.ops.archive.edit else {
            return false;
        };

        if edit.browsing {
            return pick_buttons(self.layout)
                .iter()
                .position(|button| button.contains(x, y))
                .is_some_and(|index| self.finish_folder_pick(index == 1));
        }

        if let Some(index) = edit_buttons(self.layout)
            .iter()
            .position(|button| button.contains(x, y))
        {
            self.edit_decision(index);
        } else if let Some(edit) = self.ops.archive.edit.as_mut() {
            edit.focus.pointer(Some(0), monotonic_ns());
        }

        true
    }
}

impl Operations {
    /// A focus ring is still fading; the dialog needs another frame.
    pub(in crate::app) fn overlay_easing(&self, now: u64) -> bool {
        let extract = self.archive.edit.as_ref();

        self.compress_easing(now)
            || self.ring.moving(now)
            || extract.is_some_and(|edit| edit.focus.moving(now))
    }

    pub(super) fn extract_target(&self, layout: Layout, x: i32, y: i32) -> Option<super::Target> {
        let edit = self.archive.edit.as_ref()?;

        let index = if edit.browsing {
            pick_buttons(layout)
                .iter()
                .position(|button| button.contains(x, y))
        } else {
            edit_buttons(layout)
                .iter()
                .position(|button| button.contains(x, y))
        };

        index.map(|index| super::Target::ExtractAction(edit.browsing, index))
    }
}

pub(super) fn progress_text(progress: &Progress, compressing: bool) -> String {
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
    let mut label = format!("{action} · {done}/{files} entries");

    if let Some(percent) = bytes.saturating_mul(100).checked_div(total) {
        use std::fmt::Write as _;
        let _ = write!(label, " · {percent}% · {eta}s left");
    }

    label
}
