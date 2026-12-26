use std::{
    fs::{self, Metadata},
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use stilra_image_decode::Preview;
use stilra_os_files::file_tree::{self, CopyOptions, Stage};
use stilra_sys::rename::exclusive;

use super::{
    Answer, Kind, Progress, direct,
    sharing::Sharing,
    trash,
    undo::{Change, Copied, Entry},
};

/// Metadata collected off the UI thread for a single conflict.
pub struct Details {
    pub destination: PathBuf,
    pub existing: Metadata,
    pub incoming: Metadata,
    pub same_file: bool,
    pub replace_allowed: bool,
    pub existing_preview: Option<Preview>,
    pub incoming_preview: Option<Preview>,
    pub other_conflicts: usize,
}

impl Details {
    pub fn folders(&self) -> bool {
        self.existing.is_dir() && self.incoming.is_dir()
    }

    /// True when one side is a directory and the other is not.
    pub fn type_mismatch(&self) -> bool {
        self.existing.is_dir() != self.incoming.is_dir()
    }

    pub fn newer(&self) -> bool {
        matches!((self.incoming.modified(), self.existing.modified()), (Ok(a), Ok(b)) if a > b)
    }

    pub fn existing_is_newer(&self) -> bool {
        matches!((self.incoming.modified(), self.existing.modified()), (Ok(a), Ok(b)) if a < b)
    }
}

pub(super) enum Conflict {
    Ask(Box<Details>),
    Changed(Vec<Change>),
    Merged,
    Skipped,
}

pub(super) struct Transfer<'a> {
    kind: Kind,
    source: &'a Path,
    destination: &'a Path,
    progress: &'a Progress,
    cache: &'a mut super::batch_cache::BatchCache,
    sharing: &'a mut Sharing,
    metadata: Metadata,
}

impl<'a> Transfer<'a> {
    pub fn new(
        kind: Kind,
        source: &'a Path,
        destination: &'a Path,
        progress: &'a Progress,
        cache: &'a mut super::batch_cache::BatchCache,
        sharing: &'a mut Sharing,
    ) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(source)?;
        let parent = destination
            .parent()
            .ok_or_else(|| io::Error::other("Destination has no parent"))?;
        if metadata.is_dir()
            && cache
                .canonicalize_dir(parent)?
                .starts_with(cache.canonicalize_dir(source)?)
        {
            return Err(io::Error::other("Cannot put a folder inside itself"));
        }

        Ok(Self {
            kind,
            source,
            destination,
            progress,
            cache,
            sharing,
            metadata,
        })
    }

    pub fn run(
        mut self,
        answer: Option<Answer>,
        answers: &[Option<Answer>; 2],
    ) -> io::Result<Conflict> {
        if self.kind == Kind::Move && self.source == self.destination {
            return Ok(Conflict::Skipped);
        }

        let existing = match fs::symlink_metadata(self.destination) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return self.publish(self.destination).map(Conflict::Changed);
            }
            Err(error) => return Err(error),
        };

        let same_file =
            (existing.dev(), existing.ino()) == (self.metadata.dev(), self.metadata.ino());
        let mut details = Details {
            destination: self.destination.into(),
            existing,
            incoming: self.metadata.clone(),
            same_file,
            replace_allowed: self.kind != Kind::Extract
                && !self.cache.is_virtual_fs(self.destination),
            existing_preview: None,
            incoming_preview: None,
            other_conflicts: 0,
        };

        let folders = details.folders();
        let applied = if details.type_mismatch() {
            answer
        } else {
            answer.or(answers[usize::from(folders)])
        };

        match applied {
            Some(Answer::Skip) => Ok(Conflict::Skipped),
            Some(Answer::Keep) => self.keep_both(),
            Some(Answer::Merge) if folders && !same_file => Ok(Conflict::Merged),
            Some(Answer::Replace) if !folders && !same_file && details.replace_allowed => {
                self.replace()
            }
            _ => {
                details.existing_preview = preview(self.destination, &details.existing);
                details.incoming_preview = preview(self.source, &details.incoming);
                Ok(Conflict::Ask(Box::new(details)))
            }
        }
    }

    fn keep_both(&mut self) -> io::Result<Conflict> {
        let names = files_core::conflict_names(self.destination).skip(2);

        for candidate in names {
            if file_tree::entry_exists(&candidate)? {
                continue;
            }

            match self.publish(&candidate) {
                Ok(changes) => return Ok(Conflict::Changed(changes)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }

        Err(io::Error::other("No available name"))
    }

    fn replace(&mut self) -> io::Result<Conflict> {
        if self
            .cache
            .is_either_virtual_fs(self.source, self.destination)
        {
            self.sharing.before_removing(self.destination, || Ok(()))?;
            return direct::replace(self.kind, self.source, self.destination, self.progress)
                .map(Conflict::Changed);
        }

        let stage = if self.kind == Kind::Copy {
            Some(prepare(
                self.source,
                self.destination,
                &self.progress.cancel,
                |bytes| {
                    self.progress.bytes.fetch_add(bytes, Ordering::Relaxed);
                },
            )?)
        } else {
            None
        };
        // What takes the folder's place must not take over its people.
        self.sharing.before_removing(self.destination, || Ok(()))?;
        let backup = trash::put_cached(self.destination, &self.progress.cancel, self.cache)?;

        let result = if let Some(stage) = &stage {
            publish_copy(stage, self.destination)
        } else {
            self.publish(self.destination)
        };

        match result {
            Ok(mut changes) => {
                changes.insert(0, Change::Trash(backup));
                Ok(Conflict::Changed(changes))
            }
            Err(error) => {
                let rollback = backup.apply(false, &AtomicBool::new(false)).err();
                Err(merge_errors(error, rollback))
            }
        }
    }

    fn publish(&mut self, destination: &Path) -> io::Result<Vec<Change>> {
        if matches!(self.kind, Kind::Move | Kind::Rename) {
            self.sharing.before_moving(self.source)?;
        }

        if self.cache.is_either_virtual_fs(self.source, destination) {
            return direct::publish(self.kind, self.source, destination, self.progress);
        }

        match self.kind {
            Kind::Copy => {
                let stage = prepare(self.source, destination, &self.progress.cancel, |bytes| {
                    self.progress.bytes.fetch_add(bytes, Ordering::Relaxed);
                })?;
                publish_copy(&stage, destination)
            }
            Kind::Extract => {
                let copied = Copied::new(self.source, destination)?;
                super::relocate(self.source, destination)?;
                Ok(vec![Change::Copy(copied)])
            }
            Kind::Rename => {
                let entry = Entry::capture(self.source)?;
                exclusive(self.source, destination)?;
                Ok(vec![Change::Move(
                    self.source.into(),
                    destination.into(),
                    entry,
                )])
            }
            _ => {
                let moved = move_path(self.source, destination, &self.progress.cancel, &|bytes| {
                    self.progress.bytes.fetch_add(bytes, Ordering::Relaxed);
                })?;
                Ok(vec![Change::Move(
                    self.source.into(),
                    destination.into(),
                    moved,
                )])
            }
        }
    }
}

/// The publish error, which stays the reported cause, plus a failed rollback if any.
fn merge_errors(publish: io::Error, rollback: Option<io::Error>) -> io::Error {
    match rollback {
        Some(rollback) => io::Error::new(
            publish.kind(),
            format!("{publish}; restoring the original also failed: {rollback}"),
        ),
        None => publish,
    }
}

fn publish_copy(stage: &Stage, destination: &Path) -> io::Result<Vec<Change>> {
    let payload = stage.path().join("payload");
    let copied = Copied::new(&payload, destination)?;
    super::relocate(&payload, destination)?;

    Ok(vec![Change::Copy(copied)])
}

fn preview(path: &Path, metadata: &Metadata) -> Option<Preview> {
    const LIMIT: u64 = 16 * 1024 * 1024;

    if !metadata.is_file() || metadata.len() > LIMIT {
        return None;
    }

    let mut file = stilra_sys::fs::open_regular(path).ok()?;
    let mut bytes = vec![0; 8];
    file.read_exact(&mut bytes).ok()?;

    if !bytes.starts_with(b"\xff\xd8") && bytes != b"\x89PNG\r\n\x1a\n" {
        return None;
    }

    file.take(LIMIT - 8).read_to_end(&mut bytes).ok()?;

    Preview::decode(&bytes, 56).ok()
}

pub(super) fn move_path(
    source: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<Entry> {
    checkpoint(cancel)?;

    let original = source.symlink_metadata()?;
    match exclusive(source, destination) {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            direct::move_copy(source, destination, cancel, advance)
        }
        result => result.map(|()| Entry::from_meta(&original)),
    }
}

fn prepare(
    source: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    advance: impl Fn(u64),
) -> io::Result<Stage> {
    let stage = Stage::beside(destination)?;
    let payload = stage.path().join("payload");
    let mut options = CopyOptions::default();

    if crate::devices::removable(stage.path().metadata()?.dev()) {
        options = options.removable();
    }

    file_tree::copy(source, &payload, &options, &|bytes| {
        advance(bytes);
        checkpoint(cancel)
    })?;
    checkpoint(cancel)?;
    Ok(stage)
}

pub(super) fn checkpoint(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
