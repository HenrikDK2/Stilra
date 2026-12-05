pub mod clipboard;
#[path = "extract.rs"]
pub mod extract;
mod progress;
mod transfer;
mod trash;
mod undo;

use std::{
    collections::VecDeque,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
};

use crate::compress::Compression;
use extract::Extraction;
use stilra_os::file_tree::Stage;
use transfer::{Conflict, Transfer};
use undo::{Change, History};

pub use progress::Progress;
pub use transfer::Details;
pub(crate) use undo::Copied;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Copy,
    Move,
    Trash,
    Delete,
    Rename,
    Folder,
    Extract,
    Compress,
    Undo,
    Redo,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Move => "move",
            Self::Trash => "trash",
            Self::Delete => "delete",
            Self::Rename => "rename",
            Self::Folder => "new-folder",
            Self::Extract => "extract",
            Self::Compress => "compress",
            Self::Undo => "undo",
            Self::Redo => "redo",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Skip,
    Keep,
    Replace,
    Merge,
    Retry,
    Proceed,
    Cancel,
}

pub enum Notice {
    Conflict(Box<Details>),
    ConfirmExtract,
    Error(String),
    Done(&'static str),
}

struct Item {
    source: PathBuf,
    destination: Option<PathBuf>,
    finishing_merge: bool,
}

/// One resumable batch. The app owns it only while asking for a decision.
pub struct Job {
    pub kind: Kind,
    pub total: usize,
    pub completed: usize,
    pub progress: Arc<Progress>,
    pending: VecDeque<Item>,
    changes: Vec<Change>,
    answer: Option<Answer>,
    extract: Option<Extraction>,
    stage: Option<Stage>,
    pub(crate) compress: Option<Box<Compression>>,
    answers: [Option<Answer>; 2],
}

impl Job {
    pub fn new(kind: Kind, sources: Vec<PathBuf>, destination: Option<PathBuf>) -> Self {
        let pending = sources
            .into_iter()
            .map(|source| {
                let destination = destination.as_ref().map(|destination| match kind {
                    Kind::Copy | Kind::Move => {
                        destination.join(source.file_name().unwrap_or_default())
                    }
                    _ => destination.clone(),
                });
                Item {
                    source,
                    destination,
                    finishing_merge: false,
                }
            })
            .collect::<VecDeque<_>>();
        Self {
            kind,
            total: pending.len(),
            completed: 0,
            progress: Arc::default(),
            pending,
            changes: Vec::new(),
            answer: None,
            answers: [None; 2],
            extract: None,
            stage: None,
            compress: None,
        }
    }

    pub fn answer(&mut self, answer: Answer, all: Option<bool>) {
        self.answer = Some(answer);

        if let Some(folders) = all {
            self.answers[usize::from(folders)] = Some(answer);
        }
    }

    fn checkpoint(&self) -> io::Result<()> {
        self.progress.checkpoint()
    }

    fn step(&mut self, item: &Item, answer: Option<Answer>) -> io::Result<Option<Box<Details>>> {
        let source = &item.source;

        if item.finishing_merge {
            match fs::remove_dir(source) {
                Ok(()) => self.changes.push(Change::Directory(source.clone(), false)),
                Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {}
                Err(error) => return Err(error),
            }

            return Ok(None);
        }

        match self.kind {
            Kind::Delete => stilra_os::file_tree::remove(source)?,
            Kind::Folder => {
                fs::create_dir(source)?;
                self.changes.push(Change::Directory(source.clone(), true));
            }
            Kind::Trash => self
                .changes
                .push(Change::Trash(trash::put(source, &self.progress.cancel)?)),
            Kind::Copy | Kind::Move | Kind::Rename | Kind::Extract => {
                return self.transfer(
                    source,
                    item.destination.as_deref().expect("transfer destination"),
                    answer,
                );
            }
            Kind::Undo | Kind::Redo | Kind::Compress => unreachable!(),
        }

        Ok(None)
    }

    fn transfer(
        &mut self,
        source: &Path,
        destination: &Path,
        answer: Option<Answer>,
    ) -> io::Result<Option<Box<Details>>> {
        if self.kind == Kind::Rename && source == destination {
            return Ok(None);
        }

        let transfer = Transfer::new(self.kind, source, destination, &self.progress)?;

        match transfer.run(answer, &self.answers)? {
            Conflict::Ask(details) => return Ok(Some(details)),
            Conflict::Changed(mut changes) => self.changes.append(&mut changes),
            Conflict::Merged => self.merge(source, destination)?,
            Conflict::Skipped => {}
        }

        Ok(None)
    }

    fn merge(&mut self, source: &Path, destination: &Path) -> io::Result<()> {
        let paths = if self.kind == Kind::Extract {
            crate::extract_verify::verify_children(source, &self.progress)?
        } else {
            fs::read_dir(source)?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<io::Result<Vec<_>>>()?
        };
        let mut children = Vec::with_capacity(paths.len());

        for path in paths {
            self.checkpoint()?;
            let name = path.file_name().unwrap_or_default();
            children.push(Item {
                destination: Some(destination.join(name)),
                source: path,
                finishing_merge: false,
            });
        }

        if matches!(self.kind, Kind::Move | Kind::Rename) {
            children.push(Item {
                source: source.into(),
                destination: None,
                finishing_merge: true,
            });
        }

        self.total += children.len();

        for child in children.into_iter().rev() {
            self.pending.push_front(child);
        }

        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Engine(History);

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
                Err(error) => Notice::Error(error.to_string()),
            };
        }

        if let Some(compress) = &job.compress {
            return match compress.run(&job.progress) {
                Ok(archive) => {
                    job.changes.push(Change::Copy(archive));
                    Notice::Done("ok")
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => Notice::Done("cancel"),
                Err(error) => Notice::Error(error.to_string()),
            };
        }

        match job.prepare_extract() {
            Ok(true) => {}
            Ok(false) => return Notice::ConfirmExtract,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                return Notice::Done("cancel");
            }
            Err(error) => return Notice::Error(error.to_string()),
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
                    let message = format!("{}: {error}", item.source.display());
                    job.pending.push_front(item);
                    return Notice::Error(message);
                }
            }
        }

        Notice::Done("ok")
    }

    fn completed(job: &mut Job) {
        job.completed += 1;
        job.progress
            .completed
            .store(job.completed, Ordering::Relaxed);
    }
}
