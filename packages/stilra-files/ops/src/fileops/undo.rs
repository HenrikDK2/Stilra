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

        match staged.symlink_metadata() {
            Ok(metadata) if self.matches(&metadata) => fs::remove_file(&staged),
            _ => {
                let _ = stilra_sys::rename::exclusive(&staged, &self.path);
                Err(io::Error::other("New file has been replaced or changed"))
            }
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

            let entry = trash::put_for_undo(&self.path, cancel)?;
            // A replacement may have raced the pre-check before the rename into
            // Trash. Verify the moved inode and restore if it does not match.
            if !entry.direct {
                let moved = entry.destination.symlink_metadata()?;
                if (moved.dev(), moved.ino()) != self.identity.get() {
                    let _ = entry.apply(false);
                    return Err(io::Error::other("Copied item has been replaced"));
                }
            }

            *stored = Some(entry);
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
    fn created_undo_refuses_replaced_or_nonempty_file_and_unlinks_unchanged() {
        let dir = temp_dir("created");
        let path = dir.join("fresh.txt");
        let created = Created::new(&path).unwrap();

        // Replace with a different inode.
        let other = dir.join("other.txt");
        fs::write(&other, b"").unwrap();
        fs::rename(&other, &path).unwrap();
        assert!(created.apply(false).is_err());
        assert!(path.exists(), "replacement file must not be unlinked");

        // Fresh file that stays empty and same inode is unlinked via atomic detach.
        let untouched = dir.join("empty.txt");
        let created_ok = Created::new(&untouched).unwrap();
        created_ok.apply(false).unwrap();
        assert!(!untouched.exists());
        assert!(fs::read_dir(&dir).unwrap().count() == 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copied_undo_refuses_replaced_item() {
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

        let _ = fs::remove_dir_all(&dir);
    }
}
