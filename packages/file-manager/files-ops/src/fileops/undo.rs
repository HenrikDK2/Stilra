use std::{
    cell::{Cell, RefCell},
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use files_core::UndoLog;

use super::{direct, transfer, trash};

fn move_path(source: &Path, destination: &Path, cancel: &AtomicBool) -> io::Result<()> {
    if direct::is_virtual(source, destination) {
        direct::move_path(source, destination, false, cancel, &|_| {})
    } else {
        transfer::move_path(source, destination, cancel)
    }
}

pub(super) enum Change {
    Move(PathBuf, PathBuf),
    Directory(PathBuf, bool),
    File(Created),
    Trash(trash::Stored),
    Copy(Copied),
}

/// An empty file made by New file. Undo removes only that same file while it is still empty.
pub(crate) struct Created {
    path: PathBuf,
    identity: Cell<(u64, u64)>,
}

impl Created {
    /// Exclusively creates `path`; it never follows a final symlink or replaces an item.
    pub fn new(path: &Path) -> io::Result<Self> {
        Ok(Self {
            path: path.into(),
            identity: Cell::new(Self::create(path)?),
        })
    }

    fn create(path: &Path) -> io::Result<(u64, u64)> {
        let metadata = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?
            .metadata()?;

        Ok((metadata.dev(), metadata.ino()))
    }

    fn apply(&self, forward: bool) -> io::Result<()> {
        if forward {
            self.identity.set(Self::create(&self.path)?);

            return Ok(());
        }

        let metadata = self.path.symlink_metadata()?;

        if (metadata.dev(), metadata.ino()) != self.identity.get()
            || !metadata.is_file()
            || metadata.len() != 0
        {
            return Err(io::Error::other("New file has been replaced or changed"));
        }

        fs::remove_file(&self.path)
    }
}

impl Change {
    pub fn apply(&self, forward: bool) -> io::Result<()> {
        let cancel = AtomicBool::new(false);

        match self {
            Self::Move(source, destination) if forward => move_path(source, destination, &cancel),
            Self::Move(source, destination) => move_path(destination, source, &cancel),
            Self::Directory(path, created) if forward == *created => fs::create_dir(path),
            Self::Directory(path, _) => fs::remove_dir(path),
            Self::File(created) => created.apply(forward),
            Self::Trash(entry) => entry.apply(forward),
            Self::Copy(copied) => copied.apply(forward, &cancel),
        }
    }
}

pub(crate) struct Copied {
    path: PathBuf,
    identity: Cell<(u64, u64)>,
    stored: RefCell<Option<trash::Stored>>,
}

impl Copied {
    pub fn new(staged: &Path, path: &Path) -> io::Result<Self> {
        let metadata = staged.symlink_metadata()?;
        Ok(Self {
            path: path.into(),
            identity: Cell::new((metadata.dev(), metadata.ino())),
            stored: RefCell::default(),
        })
    }

    fn apply(&self, forward: bool, cancel: &AtomicBool) -> io::Result<()> {
        let mut stored = self.stored.borrow_mut();

        if forward {
            stored.as_ref().expect("copy was undone").apply(false)?;
            let metadata = self.path.symlink_metadata()?;
            self.identity.set((metadata.dev(), metadata.ino()));
            *stored = None;
        } else {
            let metadata = self.path.symlink_metadata()?;

            if (metadata.dev(), metadata.ino()) != self.identity.get() {
                return Err(io::Error::other("Copied item has been replaced"));
            }

            *stored = Some(trash::put_for_undo(&self.path, cancel)?);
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
    pub fn record(&mut self, changes: Vec<Change>) {
        self.0.record(Batch {
            applied: Cell::new(changes.len()),
            changes,
        });
    }

    pub fn replay(&mut self, forward: bool) -> io::Result<()> {
        if forward {
            if let Some(batch) = self.0.redo() {
                for change in &batch.changes[batch.applied.get()..] {
                    change.apply(true)?;
                    batch.applied.set(batch.applied.get() + 1);
                }

                self.0.did_redo();
            }
        } else if let Some(batch) = self.0.undo() {
            for change in batch.changes[..batch.applied.get()].iter().rev() {
                change.apply(false)?;
                batch.applied.set(batch.applied.get() - 1);
            }

            self.0.did_undo();
        }

        Ok(())
    }
}
