//! Replay only the recorded entry. Renames change ctime, so compare birth time where available.
use std::{
    collections::HashMap,
    fs, io,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::Path,
    sync::atomic::AtomicBool,
    sync::{Arc, Mutex},
    time::SystemTime,
};

use super::{Change, direct, move_path, stage_detach};
use stilra_sys::rename::exclusive;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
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

#[derive(Debug)]
pub(crate) struct Entry {
    previous: Identity,
    linked: bool,
    parent: Option<(u64, u64)>,
    identity: Arc<Mutex<Identity>>,
    mode: u32,
}

impl Change {
    pub(crate) fn folder(path: &Path) -> io::Result<Self> {
        fs::create_dir(path)?;
        let entry = Entry::capture(path).map_err(|error| {
            io::Error::other(format!("Folder created but could not record undo: {error}"))
        })?;
        Ok(Self::Directory(path.into(), true, entry))
    }

    pub(crate) fn finish_merge(path: &Path) -> io::Result<Option<Self>> {
        let entry = Entry::capture(path)?;
        match fs::remove_dir(path) {
            Ok(()) => Ok(Some(Self::Directory(path.into(), false, entry))),
            Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn paths(&self) -> (&Path, &Path) {
        match self {
            Self::Move(source, destination, _) => (source, destination),
            Self::Directory(path, _, _) => (path, path),
            Self::File(file) => (&file.path, &file.path),
            Self::Copy(copy) => (&copy.path, &copy.path),
            Self::Trash(stored) => (&stored.source, &stored.destination),
        }
    }

    pub(super) fn entry(&self) -> &Entry {
        match self {
            Self::Move(_, _, entry) | Self::Directory(_, _, entry) => entry,
            Self::File(created) => &created.entry,
            Self::Copy(copied) => &copied.entry,
            Self::Trash(stored) => &stored.entry,
        }
    }

    fn entry_mut(&mut self) -> &mut Entry {
        match self {
            Self::Move(_, _, entry) | Self::Directory(_, _, entry) => entry,
            Self::File(created) => &mut created.entry,
            Self::Copy(copied) => &mut copied.entry,
            Self::Trash(stored) => &mut stored.entry,
        }
    }
}

impl Entry {
    pub(crate) fn capture(path: &Path) -> io::Result<Self> {
        Ok(Self::from_meta(&path.symlink_metadata()?))
    }

    pub(crate) fn from_meta(meta: &fs::Metadata) -> Self {
        Self::moved(meta, meta)
    }

    pub(crate) fn moved(before: &fs::Metadata, meta: &fs::Metadata) -> Self {
        Self {
            previous: Identity::of(before),
            parent: None,
            linked: !before.is_dir() && before.nlink() > 1,
            identity: Arc::new(Mutex::new(Identity::of(meta))),
            mode: meta.mode() & 0o7777,
        }
    }

    pub(crate) fn from_moved(moved: files_transfer::direct::Moved) -> Self {
        match moved {
            files_transfer::direct::Moved::Renamed(meta) => Self::from_meta(&meta),
            files_transfer::direct::Moved::Copied { before, after } => Self::moved(&before, &after),
        }
    }

    fn current(&self) -> Identity {
        *self
            .identity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    // A hard link is a name in a directory. The parent's identity survives ancestor renames.
    fn parent_of(path: &Path) -> Option<(u64, u64)> {
        let directory = path.parent()?.metadata().ok()?;
        Some((directory.dev(), directory.ino()))
    }

    // Link a batch once. Replay refreshes every alias immediately, even on a partial batch.
    pub(super) fn link<'a>(prior: impl Iterator<Item = &'a Change>, changes: &mut [Change]) {
        // A copy-move splits one hard link away from its siblings. Only the moved name
        // changes identity. Ordinary entries can follow an ancestor's rename by inode.
        let mut by_path = HashMap::new();
        let mut by_link = HashMap::new();
        let mut by_id = HashMap::new();
        for change in prior {
            let item = change.entry();
            let current = item.current();
            let destination = change.paths().1;
            if let Some(parent) = item.parent
                && let Some(name) = destination.file_name()
            {
                by_link.insert((current, parent, name.to_owned()), item.identity.clone());
            }
            by_path.insert((current, destination.to_owned()), item.identity.clone());
            by_id.insert(current, item.identity.clone());
        }
        for change in changes {
            let (source, destination) = change.paths();
            let item = change.entry();
            let current = item.current();
            let exact = by_path.remove(&(item.previous, source.to_owned()));
            let parent = if item.linked {
                Self::parent_of(destination)
            } else {
                None
            };
            let shared = if item.linked {
                exact.or_else(|| {
                    by_link.remove(&(
                        item.previous,
                        Self::parent_of(source)?,
                        source.file_name()?.to_owned(),
                    ))
                })
            } else {
                exact.or_else(|| by_id.remove(&item.previous))
            };
            let destination = destination.to_owned();
            let item = change.entry_mut();
            if let Some(shared) = shared {
                *shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = current;
                item.identity = shared;
            }
            item.parent = parent;
            if let Some(parent) = parent
                && let Some(name) = destination.file_name()
            {
                by_link.insert((current, parent, name.to_owned()), item.identity.clone());
            }
            by_path.insert((current, destination), item.identity.clone());
            by_id.insert(current, item.identity.clone());
        }
    }

    pub(crate) fn adopt(&self, moved: &Self) {
        *self
            .identity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = moved.current();
    }

    pub(super) fn matches(&self, meta: &fs::Metadata) -> bool {
        self.current() == Identity::of(meta)
    }

    pub(super) fn refresh(&self, meta: &fs::Metadata) {
        *self
            .identity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Identity::of(meta);
    }

    pub(crate) fn verify(&self, path: &Path) -> io::Result<()> {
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
        self.adopt(&moved);
        Ok(())
    }

    pub(super) fn remove_directory(&self, path: &Path) -> io::Result<()> {
        self.detached(path, |held| fs::remove_dir(held))
    }

    pub(super) fn create_directory(&self, path: &Path) -> io::Result<()> {
        let stage = stilra_os_files::file_tree::Stage::beside(path)?;
        let held = stage.path().join("folder");
        fs::DirBuilder::new().mode(0o700).create(&held)?;
        fs::set_permissions(&held, fs::Permissions::from_mode(self.mode))?;
        let identity = Identity::of(&held.symlink_metadata()?);
        exclusive(&held, path)?;
        *self
            .identity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = identity;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
