use super::{App, Arc, Job, Operations, Progress};
use files_core::Entries;
use std::path::Path;

impl App {
    pub(super) fn settle_creation(&mut self, job: &Job, success: bool) {
        if self.ops.finish_creation(&job.progress, success) {
            self.select_created();
        }
    }
}

impl Operations {
    fn finish_creation(&mut self, progress: &Arc<Progress>, success: bool) -> bool {
        let Some(created) = self
            .created
            .as_mut()
            .filter(|created| Arc::ptr_eq(&created.progress, progress))
        else {
            return false;
        };

        if !success {
            self.created = None;
            return false;
        }

        created.completed = true;
        true
    }

    pub(in crate::app) fn created_row(
        &mut self,
        folder: &Path,
        entries: &Entries,
    ) -> Option<usize> {
        let created = self.created.as_ref()?;
        if created.path.parent() != Some(folder) {
            self.created = None;
            return None;
        }

        if !created.completed {
            return None;
        }

        let id = entries.find(created.path.file_name()?)?;
        self.created = None;
        entries.visible().iter().position(|&entry| entry == id)
    }
}

#[test]
fn creation_needs_matching_success_folder_and_visible_name() {
    use super::{Creation, Kind};
    let mut entries = Entries::default();
    let folder = Path::new("/a");
    let path = folder.join("note");
    let job = Job::new(Kind::File, vec![path.clone()], None);
    let unrelated = Job::new(Kind::File, vec![path.clone()], None);
    let create = || {
        Some(Creation {
            path: path.clone(),
            progress: job.progress.clone(),
            completed: false,
        })
    };

    let mut ops = Operations::default();
    ops.created = create();
    assert!(!ops.finish_creation(&unrelated.progress, true));
    assert!(
        ops.created
            .as_ref()
            .is_some_and(|created| !created.completed)
    );
    assert!(!ops.finish_creation(&job.progress, false));
    assert!(ops.created.is_none());

    ops.created = create();
    assert!(ops.finish_creation(&job.progress, true));
    assert_eq!(ops.created_row(folder, &entries), None);
    entries
        .push("note".as_ref(), files_core::Kind::File)
        .unwrap();
    entries.view(Default::default(), false, "");
    assert_eq!(ops.created_row(folder, &entries), Some(0));
    for (directory, query) in [("/b", ""), ("/a", "missing")] {
        ops.created = create();
        assert_eq!(ops.created_row(folder, &entries), None);
        assert!(ops.finish_creation(&job.progress, true));
        entries.view(Default::default(), false, query);
        assert_eq!(ops.created_row(Path::new(directory), &entries), None);
        assert!(ops.created.is_none());
    }
}
