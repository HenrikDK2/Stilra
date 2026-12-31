//! High-level file operations engine, job queue, undo/redo, trash, extraction, clipboard, and terminal launch.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

mod batch_move;
pub mod clipboard;
mod direct_publish;
mod elevate;
mod engine;
pub mod extract;
mod sharing;
mod transfer;
pub mod trash;
mod undo;

use std::{
    collections::VecDeque,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
};

use extract::Extraction;
use files_archiver::compress::Compression;
pub use files_core::Stamp;
pub use files_transfer::{Item, Progress, batch_cache, checkpoint, direct, relocate, terminal};
use sharing::Sharing;
use stilra_os_files::file_tree::Stage;
use transfer::{Conflict, Transfer};
use undo::{Change, Created, History};

pub use elevate::set_remove_helper;
pub use engine::Engine;
pub use transfer::Details;
pub use trash::TrashUnsupported;
pub(crate) use undo::Copied;

/// A rename changes ctime. The object and data must still match.
pub(crate) fn verify_move(stamp: Stamp, path: &Path) -> io::Result<()> {
    let now = Stamp::from(&path.symlink_metadata()?);
    if !stamp.matches_moved(now) {
        return Err(io::Error::other("The archive was replaced or changed"));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Copy,
    Move,
    Trash,
    EmptyTrash,
    Restore,
    Link,
    Delete,
    Rename,
    Folder,
    File,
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
            Self::EmptyTrash => "empty-trash",
            Self::Restore => "restore",
            Self::Link => "link",
            Self::Delete => "delete",
            Self::Rename => "rename",
            Self::Folder => "new-folder",
            Self::File => "new-file",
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
    /// Permanently delete the failed item with administrator rights.
    Elevate,
    /// As `Elevate`, and batch later permission errors into one prompt.
    ElevateAll,
}

pub enum Notice {
    Conflict(Box<Details>),
    ConfirmExtract,
    Error(String),
    Done(&'static str),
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
    archive_to_trash: Option<Box<(PathBuf, Stamp)>>,
    pub archive_warning: Option<String>,
    pub failed_source: Option<PathBuf>,
    stage: Option<Stage>,
    pub(crate) compress: Option<Box<Compression>>,
    answers: [Option<Answer>; 2],
    elevation: elevate::Elevation,
    cache: batch_cache::BatchCache,
    sharing: Sharing,
    /// Moves copied but not finished. Dropping it removes the copies; no source is gone yet.
    batch: Option<Box<direct::Batch>>,
}

impl Job {
    pub fn new(kind: Kind, sources: Vec<PathBuf>, destination: Option<PathBuf>) -> Self {
        let pending = sources
            .into_iter()
            .map(|source| {
                let destination = destination.as_ref().map(|destination| match kind {
                    Kind::Copy | Kind::Move | Kind::Link => {
                        destination.join(source.file_name().unwrap_or_default())
                    }
                    _ => destination.clone(),
                });
                Item::new(source, destination)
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
            archive_to_trash: None,
            archive_warning: None,
            failed_source: None,
            stage: None,
            compress: None,
            elevation: Default::default(),
            cache: batch_cache::BatchCache::default(),
            sharing: Sharing::default(),
            batch: None,
        }
    }

    /// Whether the sidebar Trash count needs refreshing after this operation.
    pub fn affects_trash(&self) -> bool {
        self.archive_to_trash.is_some()
            || matches!(
                self.kind,
                Kind::Delete
                    | Kind::EmptyTrash
                    | Kind::Restore
                    | Kind::Trash
                    | Kind::Undo
                    | Kind::Redo
            )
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
            self.sharing.before_moving(source)?;
            self.changes.extend(Change::finish_merge(source)?);
            return Ok(None);
        }

        match self.kind {
            Kind::Delete | Kind::EmptyTrash => {
                self.sharing
                    .before_removing(source, || item.verify_removal())?;
                trash::empty_item(item)?
            }
            Kind::Restore => trash::restore(source)?,
            Kind::Link => {
                let destination = item.destination.as_deref().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "Missing link destination")
                })?;
                let stage = Stage::beside(destination)?;
                let payload = stage.path().join("payload");
                std::os::unix::fs::symlink(source, &payload)?;
                let copied = Copied::new(&payload, destination)?;
                stilra_sys::rename::exclusive(&payload, destination)?;
                self.changes.push(Change::Copy(copied));
            }
            Kind::Folder => self.changes.push(Change::folder(source)?),
            Kind::File => {
                self.changes.push(Change::File(Created::new(source)?));
            }
            Kind::Trash => self.trash(source)?,
            Kind::Copy | Kind::Move | Kind::Rename | Kind::Extract => {
                let destination = item.destination.as_deref().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "Missing transfer destination")
                })?;
                return self.transfer(source, destination, answer);
            }
            Kind::Undo | Kind::Redo | Kind::Compress => unreachable!("these run without items"),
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

        let transfer = Transfer::new(
            self.kind,
            source,
            destination,
            &self.progress,
            &mut self.cache,
            &mut self.sharing,
        )?;

        match transfer.run(answer, &self.answers)? {
            Conflict::Ask(details) => return Ok(Some(details)),
            Conflict::Changed(mut changes) => self.changes.append(&mut changes),
            Conflict::Merged => self.merge(source, destination)?,
            Conflict::Skipped => self.archive_to_trash = None,
        }

        Ok(None)
    }

    fn merge(&mut self, source: &Path, destination: &Path) -> io::Result<()> {
        let paths = if self.kind == Kind::Extract {
            files_archiver::extract_verify::verify_children(source, &self.progress)?
        } else {
            fs::read_dir(source)?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<io::Result<Vec<_>>>()?
        };
        let mut children = Vec::with_capacity(paths.len());

        for path in paths {
            self.checkpoint()?;
            let name = path.file_name().unwrap_or_default();
            let destination = destination.join(name);
            children.push(Item::new(path, Some(destination)));
        }

        if matches!(self.kind, Kind::Move | Kind::Rename) {
            children.push(Item {
                finishing_merge: true,
                ..Item::new(source.into(), None)
            });
        }

        self.total += children.len();

        for child in children.into_iter().rev() {
            self.pending.push_front(child);
        }

        Ok(())
    }

    /// Build a compression job from a [`Compression`] specification.
    pub fn compress(compression: Compression) -> Self {
        let mut job = Self::new(Kind::Compress, Vec::new(), None);
        job.total = compression.sources.len();
        job.compress = Some(Box::new(compression));
        job
    }

    /// Prepare permanent deletion on a loader lane before presenting confirmation.
    pub fn prepare_delete(paths: Vec<PathBuf>) -> io::Result<Self> {
        let mut job = Self::new(Kind::Delete, Vec::new(), None);
        for path in paths {
            let record = files_transfer::trash::empty::record_of(&path, true)?;
            job.pending
                .push_back(files_transfer::trash::empty::removal(path, record, false)?);
        }
        job.total = job.pending.len();
        Ok(job)
    }
}
