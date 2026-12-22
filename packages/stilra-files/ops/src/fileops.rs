mod batch_cache;
mod batch_move;
pub mod clipboard;
mod direct;
mod elevate;
mod engine;
mod item;
pub(super) use engine::Engine;
#[path = "extract.rs"]
pub mod extract;
mod progress;
mod relocate;
mod sharing;
pub mod terminal;
mod transfer;
pub(crate) mod trash;
mod undo;

use std::{
    collections::VecDeque,
    fs::{self, Metadata},
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
};

use crate::compress::Compression;
use extract::Extraction;
pub(crate) use item::Item;
use relocate::relocate;
use sharing::Sharing;
use stilra_os::file_tree::Stage;
use transfer::{Conflict, Transfer};
use undo::{Change, Created, History};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stamp {
    identity: (u64, u64),
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl From<&Metadata> for Stamp {
    fn from(item: &Metadata) -> Self {
        Self {
            identity: (item.dev(), item.ino()),
            size: item.len(),
            modified: (item.mtime(), item.mtime_nsec()),
            changed: (item.ctime(), item.ctime_nsec()),
        }
    }
}

impl Stamp {
    /// A rename changes ctime. The object and data must still match.
    fn verify_move(self, path: &Path) -> io::Result<()> {
        let now = Self::from(&path.symlink_metadata()?);
        if now
            != (Self {
                changed: now.changed,
                ..self
            })
        {
            return Err(io::Error::other("The archive was replaced or changed"));
        }
        Ok(())
    }
}

pub use progress::Progress;
pub use transfer::Details;
pub use trash::TrashUnsupported;
pub(crate) use undo::Copied;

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

    /// Whether a shared folder lost its share.
    pub fn ended_sharing(&self) -> bool {
        self.sharing.changed()
    }

    /// One line about the shares that ended or stay behind.
    pub fn sharing_summary(&self) -> Option<String> {
        self.sharing.summary()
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
                let destination = item.destination.as_deref().expect("link destination");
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
            Kind::Trash => {
                self.sharing.before_removing(source, || Ok(()))?;
                let stored = trash::put_cached(source, &self.progress.cancel, &mut self.cache)?;
                self.changes.push(Change::Trash(stored));
            }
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
}
