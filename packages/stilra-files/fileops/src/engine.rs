use super::*;

#[derive(Default)]
pub struct Engine(History);

impl Engine {
    pub fn run(&mut self, mut job: Job) -> (Job, Notice) {
        job.failed_source = None;
        let notice = self.advance(&mut job);

        if matches!(notice, Notice::Error(_)) {
            job.archive_to_trash = None;
            job.sharing.stopped();
        }

        if matches!(notice, Notice::Done(_)) {
            job.stage = None;
            job.batch = None;
            job.sharing.finish();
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
            return self.replay(job);
        }

        if let Some(compress) = &job.compress {
            return match compress.run(&job.progress) {
                Ok((meta, destination)) => {
                    job.changes
                        .push(Change::Copy(Copied::from_meta(&meta, &destination)));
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

        if let Some(notice) = Self::run_items(job) {
            return notice;
        }

        if job.has_deferred()
            && let Some(notice) = job.flush_elevated()
        {
            return notice;
        }

        Self::finish(job)
    }

    /// Works through the pending items until one needs an answer or ends the job.
    fn run_items(job: &mut Job) -> Option<Notice> {
        while let Some(item) = job.pending.pop_front() {
            if job.checkpoint().is_err() {
                return Some(Notice::Done("cancel"));
            }

            let answer = job.answer.take();

            if answer.is_none() && (job.batches(&item) || job.batch.is_some()) {
                if let Some(notice) = Self::batch(job, item) {
                    return Some(notice);
                }
                continue;
            }

            if answer == Some(Answer::Skip) {
                job.archive_to_trash = None;
                Self::completed(job);
                continue;
            }

            if job.elevate_answer(answer) {
                if let Some(notice) = job.elevate_now(item) {
                    return Some(notice);
                }

                continue;
            }

            match job.step(&item, answer) {
                Ok(None) => Self::completed(job),
                Ok(Some(mut conflict)) => {
                    conflict.other_conflicts = Self::other_conflicts(job, &conflict);
                    job.pending.push_front(item);
                    return Some(Notice::Conflict(conflict));
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    return Some(Notice::Done("cancel"));
                }
                Err(error) => {
                    Self::log_failure(job.kind, &item, &error);

                    if job.note_failure(&item, &error) {
                        job.defer(item);
                        continue;
                    }

                    job.failed_source = Some(item.source.clone());
                    let message = error.to_string();
                    job.pending.push_front(item);
                    return Some(Notice::Error(message));
                }
            }
        }

        None
    }

    fn replay(&mut self, job: &mut Job) -> Notice {
        let forward = job.kind == Kind::Redo;
        let replayed = self
            .0
            .replay(forward, &job.progress.cancel, &mut job.sharing);

        match replayed {
            Ok(()) => Notice::Done("ok"),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => Notice::Done("cancel"),
            Err(error) => Self::failure(job.kind, None, &error),
        }
    }

    /// Copies `item` into the open batch, and settles the batch when the next move cannot join.
    fn batch(job: &mut Job, item: Item) -> Option<Notice> {
        // The file or its name changed since the batch looked ahead at it.
        if !job.joins(&item) {
            job.pending.push_front(item);
            return Self::settle(job);
        }

        match job.batch_move(&item) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                return Some(Notice::Done("cancel"));
            }
            // The single move finds the same problem and reports it.
            Err(_) => job.pending.push_front(Item {
                alone: true,
                ..item
            }),
        }

        if job.pending.front().is_some_and(|next| job.joins(next)) {
            None
        } else {
            Self::settle(job)
        }
    }

    /// Finishes the moves that wait for their shared flush.
    fn settle(job: &mut Job) -> Option<Notice> {
        let failed = match job.settle_moves() {
            Ok(failed) => failed,
            Err(_) => return Some(Notice::Done("cancel")),
        };

        for (item, error) in &failed {
            Self::log_failure(job.kind, item, error);
        }

        let message = failed.first().map(|(item, error)| {
            job.failed_source = Some(item.source.clone());
            error.to_string()
        });
        for (item, _) in failed.into_iter().rev() {
            job.pending.push_front(item);
        }

        message.map(Notice::Error)
    }

    fn log_failure(kind: Kind, item: &Item, error: &io::Error) {
        stilra_log::warn!(
            "action",
            operation = kind.label(),
            path = item.source,
            destination = item.destination,
            errno = error.raw_os_error(),
            "file operation failed: {error}"
        );
    }

    fn finish(job: &mut Job) -> Notice {
        if let Some(source) = &job.archive_to_trash
            && job
                .progress
                .archive_skipped
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_empty()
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
        job.complete(1);
    }
}
