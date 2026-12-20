//! Replay only the recorded entry. Renames change ctime, so compare birth time where available.
use std::{
    cell::Cell,
    fs, io,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::Path,
    sync::atomic::AtomicBool,
    time::SystemTime,
};

use super::{Change, direct, move_path, stage_detach};
use stilra_sys::rename::exclusive;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Identity {
    device: u64,
    inode: u64,
    created: Option<SystemTime>,
}

impl Identity {
    fn of(meta: &fs::Metadata) -> Self {
        Self {
            device: meta.dev(),
            inode: meta.ino(),
            // Some filesystems provide no birth timestamp.
            created: meta.created().ok(),
        }
    }
}

pub(in crate::fileops) struct Entry {
    pub(super) identity: Cell<Identity>,
    mode: u32,
}

impl Change {
    pub(in crate::fileops) fn folder(path: &Path) -> io::Result<Self> {
        fs::create_dir(path)?;
        let entry = Entry::capture(path).map_err(|error| {
            io::Error::other(format!("Folder created but could not record undo: {error}"))
        })?;
        Ok(Self::Directory(path.into(), true, entry))
    }

    pub(in crate::fileops) fn finish_merge(path: &Path) -> io::Result<Option<Self>> {
        let entry = Entry::capture(path)?;
        match fs::remove_dir(path) {
            Ok(()) => Ok(Some(Self::Directory(path.into(), false, entry))),
            Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) fn entry(&self) -> Option<&Entry> {
        match self {
            Self::Move(_, _, entry) | Self::Directory(_, _, entry) => Some(entry),
            Self::File(created) => Some(&created.entry),
            Self::Copy(copied) => Some(&copied.entry),
            Self::Trash(_) => None,
        }
    }
}

impl Entry {
    pub(in crate::fileops) fn capture(path: &Path) -> io::Result<Self> {
        Ok(Self::from_meta(&path.symlink_metadata()?))
    }

    pub(in crate::fileops) fn from_meta(meta: &fs::Metadata) -> Self {
        Self {
            identity: Cell::new(Identity::of(meta)),
            mode: meta.mode() & 0o7777,
        }
    }

    pub(super) fn matches(&self, meta: &fs::Metadata) -> bool {
        self.identity.get() == Identity::of(meta)
    }

    pub(super) fn refresh(&self, meta: &fs::Metadata) {
        self.identity.set(Identity::of(meta));
    }

    fn verify(&self, path: &Path) -> io::Result<()> {
        if !self.matches(&path.symlink_metadata()?) {
            return Err(io::Error::other("The entry has been replaced"));
        }
        Ok(())
    }

    fn detached<T>(
        &self,
        path: &Path,
        apply: impl FnOnce(&Path) -> io::Result<T>,
    ) -> io::Result<T> {
        self.verify(path)?;
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let held = stage_detach(path, parent)?;
        match self.verify(&held).and_then(|()| apply(&held)) {
            Ok(value) => Ok(value),
            Err(error) => match exclusive(&held, path) {
                Ok(()) => Err(error),
                Err(restore) => Err(io::Error::other(format!(
                    "{error}; restoring from {} failed: {restore}",
                    held.display()
                ))),
            },
        }
    }

    pub(super) fn relocate(&self, from: &Path, to: &Path, cancel: &AtomicBool) -> io::Result<()> {
        let moved = if direct::is_virtual(from, to) {
            // Virtual backends may lack exclusive rename. Their copy path verifies cleanup.
            self.verify(from)?;
            move_path(from, to, cancel)?
        } else {
            self.detached(from, |held| move_path(held, to, cancel))?
        };
        self.refresh(&moved);
        Ok(())
    }

    pub(super) fn remove_directory(&self, path: &Path) -> io::Result<()> {
        self.detached(path, |held| fs::remove_dir(held))
    }

    pub(super) fn create_directory(&self, path: &Path) -> io::Result<()> {
        let stage = stilra_os::file_tree::Stage::beside(path)?;
        let held = stage.path().join("folder");
        fs::DirBuilder::new().mode(0o700).create(&held)?;
        fs::set_permissions(&held, fs::Permissions::from_mode(self.mode))?;
        let identity = Identity::of(&held.symlink_metadata()?);
        exclusive(&held, path)?;
        self.identity.set(identity);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
