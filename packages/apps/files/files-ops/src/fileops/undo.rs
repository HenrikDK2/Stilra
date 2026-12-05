use std::{
    cell::{Cell, RefCell},
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use files_core::UndoLog;

use super::{transfer::move_path, trash};

pub(super) enum Change {
    Move(PathBuf, PathBuf),
    Directory(PathBuf, bool),
    Trash(trash::Stored),
    Copy(Copied),
}

impl Change {
    pub fn apply(&self, forward: bool) -> io::Result<()> {
        let cancel = AtomicBool::new(false);

        match self {
            Self::Move(source, destination) if forward => move_path(source, destination, &cancel),
            Self::Move(source, destination) => move_path(destination, source, &cancel),
            Self::Directory(path, created) if forward == *created => fs::create_dir(path),
            Self::Directory(path, _) => fs::remove_dir(path),
            Self::Trash(entry) => entry.apply(forward),
            Self::Copy(copied) => copied.apply(forward, &cancel),
        }
    }
}

pub(crate) struct Copied {
    path: PathBuf,
    identity: (u64, u64),
    stored: RefCell<Option<trash::Stored>>,
}

impl Copied {
    pub fn new(staged: &Path, path: &Path) -> io::Result<Self> {
        let metadata = staged.symlink_metadata()?;
        Ok(Self {
            path: path.into(),
            identity: (metadata.dev(), metadata.ino()),
            stored: RefCell::default(),
        })
    }

    fn apply(&self, forward: bool, cancel: &AtomicBool) -> io::Result<()> {
        let mut stored = self.stored.borrow_mut();

        if forward {
            stored.as_ref().expect("copy was undone").apply(false)?;
            *stored = None;
        } else {
            let metadata = self.path.symlink_metadata()?;

            if (metadata.dev(), metadata.ino()) != self.identity {
                return Err(io::Error::other("Copied item has been replaced"));
            }

            *stored = Some(trash::put(&self.path, cancel)?);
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
