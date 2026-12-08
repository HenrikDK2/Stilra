//! Permanent delete with administrator rights after a permission error.
//! The caller confirms first; nothing here ever reaches the undo stack.

use std::collections::HashMap;

use stilra_os::permissions::{Seen, remove_elevated};

use super::{Answer, Item, Job, Kind, Notice, io, trash};

const EACCES: i32 = 13;
const EPERM: i32 = 1;

/// Per-job state for elevated deletes.
#[derive(Default)]
pub(super) struct Elevation {
    /// The last error was EACCES/EPERM on a kind that can be elevated.
    allowed: bool,
    /// Apply to every remaining permission error in this job.
    all: bool,
    /// An elevated attempt failed, so a later cancel reports an error.
    failed: bool,
    seen: HashMap<std::path::PathBuf, Seen>,
    deferred: Vec<Item>,
}

impl Elevation {
    pub fn failed(&self) -> bool {
        self.failed
    }
}

impl Job {
    /// Whether the paused error can be answered with `Answer::Elevate`.
    pub fn can_elevate(&self) -> bool {
        self.elevation.allowed
    }

    /// Items not yet processed, including the one that failed.
    pub fn remaining(&self) -> usize {
        self.pending.len()
    }

    /// Record a failed item; true when it was queued for the batch.
    pub(super) fn note_failure(&mut self, item: &Item, error: &io::Error) -> bool {
        let permission = matches!(error.raw_os_error(), Some(EACCES | EPERM))
            && matches!(self.kind, Kind::Trash | Kind::Delete | Kind::EmptyTrash);
        self.elevation.allowed = permission;

        if !permission {
            return false;
        }

        if let Ok(seen) = Seen::of(&item.source) {
            self.elevation.seen.insert(item.source.clone(), seen);
        }

        self.elevation.all
    }

    /// Whether the answer asks for elevation; remembers the batch choice.
    pub(super) fn elevate_answer(&mut self, answer: Option<Answer>) -> bool {
        if !matches!(answer, Some(Answer::Elevate | Answer::ElevateAll)) {
            return false;
        }

        self.elevation.all = answer == Some(Answer::ElevateAll);

        true
    }

    /// Handle an elevate answer for the popped item: batch it, or delete now.
    pub(super) fn elevate_now(&mut self, item: Item) -> Option<Notice> {
        self.defer(item);

        if self.elevation.all {
            None
        } else {
            self.flush_elevated()
        }
    }

    pub(super) fn defer(&mut self, item: Item) {
        self.elevation.deferred.push(item);
    }

    pub(super) fn has_deferred(&self) -> bool {
        !self.elevation.deferred.is_empty()
    }

    /// Delete everything deferred with one polkit prompt. `Some` pauses the
    /// job in its error state with the items still pending.
    pub(super) fn flush_elevated(&mut self) -> Option<Notice> {
        self.flush_with(remove_elevated)
    }

    fn flush_with(
        &mut self,
        remove: impl FnOnce(&[(std::path::PathBuf, Seen)]) -> io::Result<()>,
    ) -> Option<Notice> {
        let items = std::mem::take(&mut self.elevation.deferred);
        let targets = items
            .iter()
            .map(|item| {
                let seen = self.elevation.seen.get(&item.source).copied();
                seen.map(|seen| (item.source.clone(), seen))
                    .ok_or_else(|| io::Error::other("Item changed since the error"))
            })
            .collect::<io::Result<Vec<_>>>();
        let result = targets.and_then(|targets| remove(&targets)).and_then(|()| {
            for item in &items {
                self.forget(item)?;
            }

            Ok(())
        });

        match result {
            Ok(()) => {
                for _ in &items {
                    Self::completed(self);
                }

                None
            }
            Err(error) => {
                for item in items.into_iter().rev() {
                    self.pending.push_front(item);
                }

                self.elevation.all = false;
                self.elevation.allowed = true;
                self.elevation.failed = error.kind() != io::ErrorKind::Interrupted;
                stilra_log::warn!(
                    "action",
                    operation = self.kind.label(),
                    errno = error.raw_os_error(),
                    "elevated delete failed: {error}"
                );
                Some(Notice::Error(error.to_string()))
            }
        }
    }

    /// Trash records belong to the user, so remove them without elevation.
    fn forget(&self, item: &Item) -> io::Result<()> {
        match self.kind {
            Kind::EmptyTrash => item
                .destination
                .as_deref()
                .map_or(Ok(()), trash::remove_record),
            Kind::Delete => trash::forget(&item.source),
            _ => Ok(()),
        }
    }

    fn completed(job: &mut Job) {
        job.completed += 1;
        job.progress
            .completed
            .store(job.completed, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(code: i32) -> io::Error {
        io::Error::from_raw_os_error(code)
    }

    #[test]
    fn only_permission_errors_offer_elevation() {
        let item = |name: &str| Item {
            source: name.into(),
            destination: None,
            finishing_merge: false,
        };

        for (kind, error, allowed) in [
            (Kind::Trash, failure(EACCES), true),
            (Kind::Delete, failure(EPERM), true),
            (Kind::EmptyTrash, failure(EACCES), true),
            (Kind::Trash, failure(2), false),
            (Kind::Copy, failure(EACCES), false),
            (
                Kind::Trash,
                io::Error::new(io::ErrorKind::PermissionDenied, "Unsafe Trash directory"),
                false,
            ),
        ] {
            let mut job = Job::new(kind, vec!["/nonexistent/item".into()], None);
            assert!(!job.note_failure(&item("/nonexistent/item"), &error));
            assert_eq!(job.can_elevate(), allowed, "{error}");
        }
    }

    fn denied(name: &str) -> (Job, Item) {
        let path = std::path::PathBuf::from(format!("/tmp/elevate-{}-{name}", std::process::id()));
        std::fs::write(&path, b"x").unwrap();
        let mut job = Job::new(Kind::Delete, vec![path.clone()], None);
        let item = job.pending.pop_front().unwrap();
        assert!(!job.note_failure(&item, &failure(EACCES)));

        (job, item)
    }

    #[test]
    fn elevated_success_completes_items_and_never_records_undo() {
        let (mut job, item) = denied("ok");
        let path = item.source.clone();
        job.defer(item);
        assert!(job.flush_with(|_| Ok(())).is_none());
        assert_eq!((job.completed, job.changes.len()), (1, 0));
        assert!(!job.has_deferred());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn dismissed_prompt_keeps_the_job_in_its_error_state() {
        let (mut job, item) = denied("cancel");
        let path = item.source.clone();
        job.defer(item);
        let notice = job.flush_with(|_| Err(io::ErrorKind::Interrupted.into()));
        assert!(matches!(notice, Some(Notice::Error(_))));
        assert_eq!((job.remaining(), job.completed), (1, 0));
        assert!(job.can_elevate() && !job.elevation.failed());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn failed_prompt_is_reported_as_error() {
        let (mut job, item) = denied("fail");
        let path = item.source.clone();
        job.defer(item);
        let notice =
            job.flush_with(|_| Err(io::Error::other("Administrator authentication failed")));
        assert!(matches!(notice, Some(Notice::Error(message)) if message.contains("failed")));
        assert!(job.elevation.failed() && job.remaining() == 1);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn batch_collects_later_permission_errors() {
        let (mut job, first) = denied("batch");
        let path = first.source.clone();
        assert!(job.elevate_answer(Some(Answer::ElevateAll)));
        job.defer(first);
        let second = Item {
            source: path.clone(),
            destination: None,
            finishing_merge: false,
        };

        assert!(job.note_failure(&second, &failure(EPERM)));
        job.defer(second);
        let mut calls = 0;
        assert!(
            job.flush_with(|targets| {
                calls += targets.len();
                Ok(())
            })
            .is_none()
        );
        assert_eq!((calls, job.completed), (2, 2));
        std::fs::remove_file(path).unwrap();
    }
}
