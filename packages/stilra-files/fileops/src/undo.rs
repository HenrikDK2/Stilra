use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use files_core::UndoLog;

use super::{direct, sharing::Sharing, transfer, trash};
mod entry;
pub(super) use entry::Entry;

fn move_path(source: &Path, destination: &Path, cancel: &AtomicBool) -> io::Result<Entry> {
    if direct::is_virtual(source, destination) {
        direct::move_path(source, destination, false, cancel, &|_| {}).map(Entry::from_moved)
    } else {
        transfer::move_path(source, destination, cancel, &|_| {})
    }
}

pub(super) enum Change {
    Move(PathBuf, PathBuf, Entry),
    Directory(PathBuf, bool, Entry),
    File(Created),
    Trash(trash::Stored),
    Copy(Copied),
}

/// An empty file made by New file. Undo removes only that same file while it is still empty.
pub(crate) struct Created {
    path: PathBuf,
    entry: Entry,
}

impl Created {
    /// Exclusively creates `path`; it never follows a final symlink or replaces an item.
    pub fn new(path: &Path) -> io::Result<Self> {
        Ok(Self {
            path: path.into(),
            entry: Entry::from_meta(&Self::create(path)?),
        })
    }

    fn create(path: &Path) -> io::Result<fs::Metadata> {
        let metadata = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?
            .metadata()?;

        Ok(metadata)
    }

    fn matches(&self, metadata: &fs::Metadata) -> bool {
        self.entry.matches(metadata) && metadata.is_file() && metadata.len() == 0
    }

    fn apply(&self, forward: bool) -> io::Result<()> {
        if forward {
            self.entry.refresh(&Self::create(&self.path)?);

            return Ok(());
        }

        if !self.matches(&self.path.symlink_metadata()?) {
            return Err(io::Error::other("New file has been replaced or changed"));
        }

        // Atomically detach the path to a private sibling name, then re-verify
        // the detached inode before unlinking so a concurrent replacement is
        // never unlinked.
        let parent = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("Missing parent directory"))?;
        let staged = stage_detach(&self.path, parent)?;
        self.finish_detached(&staged)
    }

    fn finish_detached(&self, staged: &Path) -> io::Result<()> {
        match staged.symlink_metadata() {
            Ok(metadata) if self.matches(&metadata) => fs::remove_file(staged),
            _ => match stilra_sys::rename::exclusive(staged, &self.path) {
                Ok(()) => Err(io::Error::other("New file has been replaced or changed")),
                Err(restore) => Err(io::Error::other(format!(
                    "New file has been replaced or changed; restoring from {} failed: {restore}",
                    staged.display()
                ))),
            },
        }
    }
}

fn stage_detach(path: &Path, parent: &Path) -> io::Result<PathBuf> {
    for _ in 0..4 {
        let candidate = parent.join(format!(".stilra-undo-{}", stilra_os_api::random::hex(12)?));
        match stilra_sys::rename::exclusive(path, &candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Could not allocate undo staging name",
    ))
}

impl Change {
    /// Sharing ends before a replay takes a shared folder away.
    fn end_sharing(&self, forward: bool, sharing: &mut Sharing) -> io::Result<()> {
        let ended = match self {
            Self::Move(source, destination, _) => {
                return sharing.before_moving(if forward { source } else { destination });
            }
            // The other direction creates the folder.
            Self::Directory(_, created, _) if forward == *created => return Ok(()),
            Self::Directory(path, true, entry) => sharing.before_removing(path, || {
                entry.verify(path)?;
                // Undo refuses a folder that has something in it by now.
                match fs::read_dir(path)?.next() {
                    Some(_) => Err(io::ErrorKind::DirectoryNotEmpty.into()),
                    None => Ok(()),
                }
            }),
            // Its contents were merged into another folder.
            Self::Directory(path, false, _) => return sharing.before_moving(path),
            Self::Trash(stored) if forward => {
                sharing.before_removing(&stored.source, || stored.entry.verify(&stored.source))
            }
            Self::Copy(copied) if !forward => {
                sharing.before_removing(&copied.path, || copied.entry.verify(&copied.path))
            }
            Self::Trash(_) | Self::Copy(_) | Self::File(_) => return Ok(()),
        };
        ended.map(drop)
    }

    pub fn apply(&self, forward: bool, cancel: &AtomicBool) -> io::Result<()> {
        transfer::checkpoint(cancel)?;

        match self {
            Self::Move(source, destination, entry) if forward => {
                entry.relocate(source, destination, cancel)
            }
            Self::Move(source, destination, entry) => entry.relocate(destination, source, cancel),
            Self::Directory(path, created, entry) if forward == *created => {
                entry.create_directory(path)
            }
            Self::Directory(path, _, entry) => entry.remove_directory(path),
            Self::File(created) => created.apply(forward),
            Self::Trash(entry) => entry.apply(forward, cancel),
            Self::Copy(copied) => copied.apply(forward, cancel),
        }
    }
}

pub(crate) struct Copied {
    path: PathBuf,
    entry: Entry,
    stored: RefCell<Option<trash::Stored>>,
}

impl Copied {
    pub fn new(staged: &Path, path: &Path) -> io::Result<Self> {
        let metadata = staged.symlink_metadata()?;
        Ok(Self::from_meta(&metadata, path))
    }

    pub(crate) fn from_meta(metadata: &fs::Metadata, path: &Path) -> Self {
        Self {
            path: path.into(),
            entry: Entry::from_meta(metadata),
            stored: RefCell::default(),
        }
    }

    fn apply(&self, forward: bool, cancel: &AtomicBool) -> io::Result<()> {
        let mut stored = self.stored.borrow_mut();

        if forward {
            stored
                .as_ref()
                .ok_or_else(|| io::Error::other("Copy was not undone"))?
                .apply(false, cancel)?;
            let metadata = self.path.symlink_metadata()?;
            self.entry.refresh(&metadata);
            *stored = None;
        } else {
            let metadata = self.path.symlink_metadata()?;

            if !self.entry.matches(&metadata) {
                return Err(io::Error::other("Copied item has been replaced"));
            }

            let entry = trash::put_for_undo(&self.path, cancel)?;
            self.verify_trashed(&entry)?;
            *stored = Some(entry);
        }

        Ok(())
    }

    /// A replacement may have raced the pre-check before the rename into Trash.
    /// Verify the moved inode and restore (propagating any restore failure) if mismatched.
    fn verify_trashed(&self, entry: &trash::Stored) -> io::Result<()> {
        if !entry.direct {
            let moved = entry.destination.symlink_metadata()?;
            if !self.entry.matches(&moved) {
                entry.apply(false, &AtomicBool::new(false))?;
                return Err(io::Error::other("Copied item has been replaced"));
            }
        }
        Ok(())
    }
}

struct Batch {
    changes: Vec<Change>,
    applied: Cell<usize>,
}

#[derive(Default)]
pub(super) struct History(UndoLog<Batch>);

impl History {
    pub fn record(&mut self, mut changes: Vec<Change>) {
        Entry::link(
            self.0.entries().flat_map(|batch| &batch.changes),
            &mut changes,
        );
        self.0.record(Batch {
            applied: Cell::new(changes.len()),
            changes,
        });
    }

    pub fn replay(
        &mut self,
        forward: bool,
        cancel: &AtomicBool,
        sharing: &mut Sharing,
    ) -> io::Result<()> {
        if forward {
            if let Some(batch) = self.0.redo() {
                for change in &batch.changes[batch.applied.get()..] {
                    change.end_sharing(true, sharing)?;
                    change.apply(true, cancel)?;
                    batch.applied.set(batch.applied.get() + 1);
                }

                self.0.did_redo();
            }
        } else if let Some(batch) = self.0.undo() {
            for change in batch.changes[..batch.applied.get()].iter().rev() {
                change.end_sharing(false, sharing)?;
                change.apply(false, cancel)?;
                batch.applied.set(batch.applied.get() - 1);
            }

            self.0.did_undo();
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
