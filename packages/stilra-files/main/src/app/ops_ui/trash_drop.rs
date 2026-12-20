use std::path::PathBuf;

use files_ops::fileops::{Job, Kind};

use super::{App, Dialog};

impl App {
    pub(super) fn confirm_delete(&mut self, paths: Vec<PathBuf>) {
        let Some(first) = paths.first() else {
            return;
        };
        self.ops.delete_request = self.ops.delete_request.wrapping_add(1);
        if !self.lanes.load(
            self.navigation.generation,
            self.mounts.device(first),
            files_ops::lanes::Priority::Visible,
            files_ops::loader::Task::PrepareDelete(self.ops.delete_request, paths),
        ) {
            self.report("Could not check items for deletion".into());
        }
    }

    pub(in crate::app) fn delete_prepared(
        &mut self,
        token: u64,
        id: u64,
        result: std::io::Result<Box<Job>>,
    ) {
        if token != self.navigation.generation
            || id != self.ops.delete_request
            || self.ops.confirmation.is_some()
            || self.ops.sheet
        {
            return;
        }
        let job = match result {
            Ok(job) => job,
            Err(error) => {
                self.report(format!("Could not check items for deletion: {error}"));
                return;
            }
        };
        self.ops.confirmation = Some(Dialog::delete(job));
        self.ops.sheet = true;
        self.operation_damage();
    }

    pub(super) fn restore_selected(&mut self) {
        let sources = self.selected_paths();

        if !sources.is_empty() && files_ops::places::in_trash(self.current()) {
            self.enqueue(Job::new(Kind::Restore, sources, None));
        }
    }

    /// Queues a drop onto `folder`; Trash takes it as a trash or delete request.
    pub(super) fn accept_drop(&mut self, folder: PathBuf, kind: Kind, paths: Vec<PathBuf>) -> bool {
        if paths.is_empty() {
            false
        } else if files_ops::places::in_trash(&folder) {
            self.trash_dropped(paths)
        } else {
            self.enqueue(Job::new(kind, paths, Some(folder)))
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

        self.confirm_delete(trashed);

        true
    }
}
