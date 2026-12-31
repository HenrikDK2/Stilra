pub mod folder;
pub mod keys;
pub mod probe;

use std::path::PathBuf;

use files_app_state::{App, Host};
use files_dialogs::extract::{
    ArchiveIntent, DestinationEdit, edit_buttons, pick_buttons, probe::PendingProbe,
};
use files_menu::commands::ExtractAction;
use files_ops::{
    extract::Placement,
    fileops::{Job, Progress, Stamp},
    lanes::Priority,
    loader::Task,
};
use stilra_app::ui::{TextEdit, interact::FocusRing};
use stilra_os_files::filename::is_single_component;
use stilra_sys::time::monotonic_ns;

use self::folder::ExtractFolderImpl;
use super::{OpsUiImpl, queue::QueueImpl};

pub trait ExtractImpl {
    fn report_skipped_extract(&mut self, progress: &Progress);
    fn lookup_archiver(&mut self);
    fn archiver_available(&self) -> bool;
    fn archiver_reply(&mut self, command: String, found: bool);
    fn begin_extract(&mut self, source: PathBuf, to: ExtractAction);
    fn extract_job(&mut self, source: PathBuf, placement: Placement, stamp: Stamp);
    fn edit_decision(&mut self, index: usize);
    fn extract_click(&mut self, x: i32, y: i32) -> bool;
}

impl<D: Host> ExtractImpl for App<D> {
    fn report_skipped_extract(&mut self, progress: &Progress) {
        let paths = std::mem::take(
            &mut *progress
                .archive_skipped
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );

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

    fn lookup_archiver(&mut self) {
        let availability = &mut self.ops.archive.availability;
        if let Some(program) = availability.lookup(&self.settings.archiver) {
            self.lanes
                .load(0, None, Priority::Visible, Task::Archiver(program));
        }
    }

    fn archiver_available(&self) -> bool {
        self.ops.archive.availability.allows_action()
    }

    fn archiver_reply(&mut self, command: String, found: bool) {
        if self.ops.archive.availability.resolve(&command, found) {
            if found {
                self.trace.archiver_ready();
            }

            let state = if found { "ok" } else { "missing" };
            self.trace.emit(format_args!("files-archiver {state}"));
        }
    }

    fn begin_extract(&mut self, source: PathBuf, to: ExtractAction) {
        if self.ops.picking_folder() {
            return;
        }
        if !self.archiver_available() {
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
            let name = stilra_os_files::archive::stem(&source)
                .to_string_lossy()
                .into_owned();
            let end = name.len();
            let parent = source.parent().unwrap_or(self.current()).to_owned();
            self.ops.archive.edit = Some(DestinationEdit {
                source,
                stamp,
                parent,
                name: TextEdit::new(name, end),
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
            let Some(edit) = self.ops.archive.edit.take() else {
                return;
            };
            self.start_folder_pick(Box::new(edit));
        } else {
            let Some(edit) = self.ops.archive.edit.as_ref() else {
                return;
            };
            let name = edit.name.value();

            if !is_single_component(name.as_ref()) {
                self.report("Enter a folder name".into());
                return;
            }

            let Some(edit) = self.ops.archive.edit.take() else {
                return;
            };
            self.extract_job(
                edit.source,
                Placement::Folder(edit.parent.join(edit.name.value())),
                edit.stamp,
            );
        }

        self.operation_damage();
    }

    fn extract_click(&mut self, x: i32, y: i32) -> bool {
        if self.ops.picking_folder() && !self.ops.overlays_list() {
            return pick_buttons(self.layout)
                .iter()
                .position(|button| button.contains(x, y))
                .is_some_and(|index| self.finish_folder_pick(index == 1));
        }

        if !self.ops.archive.editing() {
            return false;
        }
        if let Some(index) = edit_buttons(self.layout)
            .iter()
            .position(|button| button.contains(x, y))
        {
            self.edit_decision(index);
        } else if let Some(edit) = self.ops.archive.edit.as_mut() {
            edit.focus.pointer(Some(0), monotonic_ns());
            self.operation_damage();
        }

        true
    }
}
