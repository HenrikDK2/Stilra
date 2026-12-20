use std::{
    cell::{Cell, RefCell},
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use files_core::UndoLog;

use super::{direct, transfer, trash};
mod entry;
pub(super) use entry::Entry;

fn move_path(source: &Path, destination: &Path, cancel: &AtomicBool) -> io::Result<fs::Metadata> {
    if direct::is_virtual(source, destination) {
        direct::move_path(source, destination, false, cancel, &|_| {})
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

    fn matches(&self, metadata: &fs::Metadata) -> bool {
        (metadata.dev(), metadata.ino()) == self.identity.get()
            && metadata.is_file()
            && metadata.len() == 0
    }

    fn apply(&self, forward: bool) -> io::Result<()> {
        if forward {
            self.identity.set(Self::create(&self.path)?);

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
        let candidate = parent.join(format!(".stilra-undo-{}", stilra_os::random::hex(12)?));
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
            stored
                .as_ref()
                .expect("copy was undone")
                .apply(false, cancel)?;
            let metadata = self.path.symlink_metadata()?;
            self.identity.set((metadata.dev(), metadata.ino()));
            *stored = None;
        } else {
            let metadata = self.path.symlink_metadata()?;

            if (metadata.dev(), metadata.ino()) != self.identity.get() {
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
            if (moved.dev(), moved.ino()) != self.identity.get() {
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
    pub fn record(&mut self, changes: Vec<Change>) {
        self.0.record(Batch {
            applied: Cell::new(changes.len()),
            changes,
        });
    }

    fn apply(&self, change: &Change, forward: bool, cancel: &AtomicBool) -> io::Result<()> {
        let Some(entry) = change.entry() else {
            return change.apply(forward, cancel);
        };
        let prior = entry.identity.get();
        change.apply(forward, cancel)?;
        let current = entry.identity.get();
        if current != prior {
            for other in self
                .0
                .entries()
                .flat_map(|batch| &batch.changes)
                .filter_map(Change::entry)
            {
                if other.identity.get() == prior {
                    other.identity.set(current);
                }
            }
        }
        Ok(())
    }

    pub fn replay(&mut self, forward: bool, cancel: &AtomicBool) -> io::Result<()> {
        if forward {
            if let Some(batch) = self.0.redo() {
                for change in &batch.changes[batch.applied.get()..] {
                    self.apply(change, true, cancel)?;
                    batch.applied.set(batch.applied.get() + 1);
                }

                self.0.did_redo();
            }
        } else if let Some(batch) = self.0.undo() {
            for change in batch.changes[..batch.applied.get()].iter().rev() {
                self.apply(change, false, cancel)?;
                batch.applied.set(batch.applied.get() - 1);
            }

            self.0.did_undo();
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "stilra-undo-{tag}-{}-{}",
            std::process::id(),
            stilra_os::random::hex(6).unwrap()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn created_undo_refuses_replaced_or_nonempty_and_restores_raced_detach() {
        let dir = temp_dir("created");
        let path = dir.join("fresh.txt");
        let created = Created::new(&path).unwrap();

        // Non-empty file is refused without unlinking.
        fs::write(&path, b"typed").unwrap();
        assert!(created.apply(false).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"typed");

        // Post-detach mismatch restores staged file back to original path.
        let raced = dir.join("raced.txt");
        let created_raced = Created::new(&raced).unwrap();
        fs::write(&raced, b"concurrent").unwrap();
        let staged = stage_detach(&raced, &dir).unwrap();
        assert!(created_raced.finish_detached(&staged).is_err());
        assert!(!staged.exists());
        assert_eq!(fs::read(&raced).unwrap(), b"concurrent");

        // If original path is occupied during restore, error reports stranded staged path.
        let staged2 = stage_detach(&raced, &dir).unwrap();
        fs::write(&raced, b"occupant").unwrap();
        let err = created_raced.finish_detached(&staged2).unwrap_err();
        assert!(err.to_string().contains(&staged2.display().to_string()));
        assert!(staged2.exists());

        // Unchanged empty file with matching inode is unlinked cleanly.
        let untouched = dir.join("empty.txt");
        let created_ok = Created::new(&untouched).unwrap();
        created_ok.apply(false).unwrap();
        assert!(!untouched.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copied_undo_refuses_replaced_and_verifies_trashed_inode() {
        let dir = temp_dir("copied");
        let path = dir.join("item.txt");
        fs::write(&path, b"original").unwrap();
        let copied = Copied::new(&path, &path).unwrap();

        let replacement = dir.join("replacement.txt");
        fs::write(&replacement, b"new").unwrap();
        fs::rename(&replacement, &path).unwrap();

        let cancel = AtomicBool::new(false);
        assert!(copied.apply(false, &cancel).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"new");

        // Post-trash mismatch restores the raced item via verify_trashed.
        let staged_trash = trash::put_at(
            &path,
            &cancel,
            trash::effective_uid().unwrap(),
            (dir.join("Trash"), path.clone(), true),
            false,
            None,
        )
        .unwrap();
        let err = copied.verify_trashed(&staged_trash).unwrap_err();
        assert!(err.to_string().contains("replaced"));
        assert_eq!(fs::read(&path).unwrap(), b"new");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_replay_honors_cancellation() {
        let dir = temp_dir("cancel");
        let a = dir.join("a");
        let b = dir.join("b");
        fs::write(&b, b"data").unwrap();
        let mut history = History::default();
        history.record(vec![Change::Move(
            a,
            b.clone(),
            Entry::capture(&b).unwrap(),
        )]);

        let cancelled = AtomicBool::new(true);
        let err = history.replay(false, &cancelled).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert!(b.exists(), "cancelled undo must not move file");

        let _ = fs::remove_dir_all(&dir);
    }
}
