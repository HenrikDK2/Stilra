use super::*;

#[derive(Default)]
pub(crate) struct Engine(History);

impl Engine {
    pub fn run(&mut self, mut job: Job) -> (Job, Notice) {
        let notice = self.advance(&mut job);

        if matches!(notice, Notice::Error(_)) {
            job.archive_to_trash = None;
        }

        if matches!(notice, Notice::Done(_)) {
            job.stage = None;
        }

        if matches!(notice, Notice::Done(_)) && !job.changes.is_empty() {
            self.0.record(std::mem::take(&mut job.changes));
        }

        (job, notice)
    }

    fn advance(&mut self, job: &mut Job) -> Notice {
        if job.checkpoint().is_err() {
            return Notice::Done("cancel");
        }

        if job.answer == Some(Answer::Cancel) {
            return Notice::Done(if job.elevation.failed() {
                "error"
            } else {
                "cancel"
            });
        }

        if matches!(job.kind, Kind::Undo | Kind::Redo) {
            return match self.0.replay(job.kind == Kind::Redo, &job.progress.cancel) {
                Ok(()) => Notice::Done("ok"),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => Notice::Done("cancel"),
                Err(error) => Self::failure(job.kind, None, &error),
            };
        }

        if let Some(compress) = &job.compress {
            return match compress.run(&job.progress) {
                Ok(archive) => {
                    job.changes.push(Change::Copy(archive));
                    Notice::Done("ok")
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => Notice::Done("cancel"),
                Err(error) => Self::failure(
                    job.kind,
                    compress.sources.first().map(PathBuf::as_path),
                    &error,
                ),
            };
        }

        if job.kind == Kind::EmptyTrash
            && job.total == 0
            && let Some(notice) = Self::scan_trash(job)
        {
            return notice;
        }

        match job.prepare_extract() {
            Ok(true) => {}
            Ok(false) => return Notice::ConfirmExtract,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                return Notice::Done("cancel");
            }
            Err(error) => {
                let path = job.pending.front().map(|item| item.source.as_path());
                return Self::failure(job.kind, path, &error);
            }
        }

        while let Some(item) = job.pending.pop_front() {
            if job.checkpoint().is_err() {
                return Notice::Done("cancel");
            }

            let answer = job.answer.take();

            if answer == Some(Answer::Skip) {
                job.archive_to_trash = None;
                Self::completed(job);
                continue;
            }

            if job.elevate_answer(answer) {
                if let Some(notice) = job.elevate_now(item) {
                    return notice;
                }

                continue;
            }

            match job.step(&item, answer) {
                Ok(None) => Self::completed(job),
                Ok(Some(mut conflict)) => {
                    conflict.other_conflicts = Self::other_conflicts(job, &conflict);
                    job.pending.push_front(item);
                    return Notice::Conflict(conflict);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    return Notice::Done("cancel");
                }
                Err(error) => {
                    stilra_log::warn!(
                        "action",
                        operation = job.kind.label(),
                        path = item.source,
                        destination = item.destination,
                        errno = error.raw_os_error(),
                        "file operation failed: {error}"
                    );

                    if job.note_failure(&item, &error) {
                        job.defer(item);
                        continue;
                    }

                    let message = format!("{}: {error}", item.source.display());
                    job.pending.push_front(item);
                    return Notice::Error(message);
                }
            }
        }

        if job.has_deferred()
            && let Some(notice) = job.flush_elevated()
        {
            return notice;
        }

        Self::finish(job)
    }

    fn finish(job: &mut Job) -> Notice {
        if let Some(source) = &job.archive_to_trash
            && job.progress.archive_skipped.lock().unwrap().is_empty()
            && !job.changes.is_empty()
        {
            match trash::put_unchanged(&source.0, &job.progress.cancel, source.1) {
                Ok(stored) => job.changes.push(Change::Trash(stored)),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    return Notice::Done("cancel");
                }
                Err(error) => {
                    job.archive_warning =
                        Some(format!("Could not move the archive to Trash: {error}"));
                    return Notice::Done("error");
                }
            }
        }

        Notice::Done("ok")
    }

    fn other_conflicts(job: &Job, current: &Details) -> usize {
        if current.type_mismatch() {
            return 0;
        }
        let folders = current.folders();
        job.pending
            .iter()
            .filter(|item| {
                let Some(destination) = &item.destination else {
                    return false;
                };

                let Ok(existing) = destination.symlink_metadata() else {
                    return false;
                };
                let Ok(source) = item.source.symlink_metadata() else {
                    return false;
                };
                if existing.is_dir() != source.is_dir() {
                    return false;
                }

                (existing.is_dir() && source.is_dir()) == folders
            })
            .count()
    }

    fn scan_trash(job: &mut Job) -> Option<Notice> {
        match trash::pending(&job.progress) {
            Ok(items) => {
                job.total = items.len();
                job.progress.total.store(job.total, Ordering::Relaxed);
                job.pending = items.into();
                None
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                Some(Notice::Done("cancel"))
            }
            Err(error) => Some(Self::failure(job.kind, None, &error)),
        }
    }

    fn failure(kind: Kind, path: Option<&Path>, error: &io::Error) -> Notice {
        stilra_log::warn!(
            "action",
            operation = kind.label(),
            path = path,
            errno = error.raw_os_error(),
            "file operation failed: {error}"
        );
        Notice::Error(error.to_string())
    }

    fn completed(job: &mut Job) {
        job.completed += 1;
        job.progress
            .completed
            .store(job.completed, Ordering::Relaxed);
    }
}
