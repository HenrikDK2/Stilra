use super::*;

#[derive(Default)]
pub(crate) struct Engine(History);

impl Engine {
    pub fn run(&mut self, mut job: Job) -> (Job, Notice) {
        let notice = self.advance(&mut job);

        if matches!(notice, Notice::Done(_)) {
            job.stage = None;
        }

        if matches!(notice, Notice::Done(_)) && !job.changes.is_empty() {
            self.0.record(std::mem::take(&mut job.changes));
        }

        (job, notice)
    }

    fn advance(&mut self, job: &mut Job) -> Notice {
        if job.checkpoint().is_err() || job.answer == Some(Answer::Cancel) {
            return Notice::Done("cancel");
        }

        if matches!(job.kind, Kind::Undo | Kind::Redo) {
            return match self.0.replay(job.kind == Kind::Redo) {
                Ok(()) => Notice::Done("ok"),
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

        if job.kind == Kind::EmptyTrash && job.total == 0 {
            match trash::pending(&job.progress) {
                Ok(items) => {
                    job.total = items.len();
                    job.progress.total.store(job.total, Ordering::Relaxed);
                    job.pending = items.into();
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    return Notice::Done("cancel");
                }
                Err(error) => return Self::failure(job.kind, None, &error),
            }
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
                Self::completed(job);
                continue;
            }

            match job.step(&item, answer) {
                Ok(None) => Self::completed(job),
                Ok(Some(mut conflict)) => {
                    conflict.other_conflicts = job
                        .pending
                        .iter()
                        .filter(|item| {
                            let Some(destination) = &item.destination else {
                                return false;
                            };

                            let Ok(existing) = destination.symlink_metadata() else {
                                return false;
                            };

                            let folders = existing.is_dir()
                                && item
                                    .source
                                    .symlink_metadata()
                                    .is_ok_and(|source| source.is_dir());
                            folders == conflict.folders()
                        })
                        .count();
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
                    let message = format!("{}: {error}", item.source.display());
                    job.pending.push_front(item);
                    return Notice::Error(message);
                }
            }
        }

        Notice::Done("ok")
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
