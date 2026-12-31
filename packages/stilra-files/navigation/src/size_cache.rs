use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use files_core::Entries;
use files_ops::folder_size::CachedFolders;

#[cfg(test)]
mod tests;

/// Folders whose measured subfolder sizes stay remembered.
const FOLDERS: usize = 128;
/// Remembered subfolders per folder.
const PER_FOLDER: usize = 16_384;
/// Maximum distinct subtree parent folders updated from a single recursive folder scan.
const MAX_SUBTREE_PARENTS: usize = 32;
/// Dedicated loader tokens for asynchronous folder size cache load/save.
pub const LOAD_TOKEN: u64 = u64::MAX - 20;
pub const SAVE_TOKEN: u64 = u64::MAX - 21;
/// Maximum time closing waits for an in-flight cache write.
pub const CLOSE_WAIT_NS: u64 = 300_000_000;

pub type Sizes = HashMap<OsString, (u64, Option<i64>)>;

/// Measured subfolder sizes of recently visited folders, newest first. An entry is reused
/// only while the subfolder's modification time is unchanged, so revisiting a folder shows
/// its size order on the first frame.
#[derive(Default)]
pub struct SizeCache {
    folders: Vec<(PathBuf, Sizes)>,
    disk_path: Option<PathBuf>,
    pub load_requested: bool,
    pub dirty: bool,
    pub saving: bool,
    pub close_due: Option<u64>,
}

impl SizeCache {
    /// Configures the default XDG cache path without performing any synchronous disk I/O.
    pub fn attach_disk(&mut self) {
        if let Some(path) = stilra_os_api::xdg::cache_home() {
            self.disk_path = Some(path.join("wm/files/folder-sizes.bin"));
        }
    }

    /// Merges entries loaded asynchronously from disk without overwriting fresher
    /// in-memory measurements or marking the cache dirty.
    pub fn merge_loaded(&mut self, loaded: CachedFolders) {
        for (folder, disk_sizes) in loaded {
            if let Some((_, existing)) = self.folders.iter_mut().find(|(path, _)| path == &folder) {
                for (name, value) in disk_sizes {
                    if existing.len() >= PER_FOLDER {
                        break;
                    }

                    existing.entry(name).or_insert(value);
                }
            } else if self.folders.len() < FOLDERS {
                self.folders.push((folder, disk_sizes));
            }
        }
    }

    pub fn has_folder(&self, folder: &Path) -> bool {
        self.folders.iter().any(|(path, _)| path == folder)
    }

    pub fn known(&self, folder: &Path) -> Sizes {
        self.folders
            .iter()
            .find(|(path, _)| path == folder)
            .map(|(_, sizes)| sizes.clone())
            .unwrap_or_default()
    }

    pub fn forget(&mut self, folder: &Path) {
        let before = self.folders.len();
        self.folders.retain(|(path, _)| path != folder);

        if self.folders.len() != before {
            self.dirty = true;
        }
    }

    /// Merges newly measured subfolders of `entries` into any existing cached map for
    /// `folder`, keeping cached sizes of still-present unmeasured subfolders and pruning
    /// names that no longer exist.
    pub fn remember(&mut self, folder: &Path, entries: &Entries) {
        let mut live_dirs = HashSet::new();

        for (_, id) in entries.indexed_from(0) {
            if entries.kind(id).is_some_and(files_core::Kind::is_directory)
                && let Some(name) = entries.name(id)
            {
                live_dirs.insert(name);
            }
        }

        let existing = self
            .folders
            .iter()
            .find(|(path, _)| path == folder)
            .map(|(_, sizes)| sizes);
        let mut sizes = existing.cloned().unwrap_or_default();
        sizes.retain(|name, _| live_dirs.contains(name.as_os_str()));

        for (_, id) in entries.indexed_from(0) {
            let (Some(name), Some(bytes)) = (entries.name(id), entries.size(id)) else {
                continue;
            };

            if entries.kind(id).is_some_and(files_core::Kind::is_directory)
                && !entries.needs_directory_size(id)
                && (sizes.len() < PER_FOLDER || sizes.contains_key(name))
            {
                sizes.insert(name.to_owned(), (bytes, entries.modified(id)));
            }
        }

        if sizes.is_empty() {
            self.forget(folder);
            return;
        }

        let unchanged = self
            .folders
            .first()
            .is_some_and(|(path, current)| path == folder && current == &sizes);

        if unchanged {
            return;
        }

        self.folders.retain(|(path, _)| path != folder);
        self.folders.insert(0, (folder.to_owned(), sizes));
        self.folders.truncate(FOLDERS);
        self.dirty = true;
    }

    /// Records a single measured child folder under `parent`, moving `parent` to MRU slot 0.
    pub fn remember_one(&mut self, parent: &Path, name: &OsStr, bytes: u64, modified: Option<i64>) {
        if name.is_empty() {
            return;
        }

        let value = (bytes, modified);

        if let Some(pos) = self.folders.iter().position(|(path, _)| path == parent) {
            let unchanged = pos == 0 && self.folders[0].1.get(name) == Some(&value);
            if unchanged {
                return;
            }

            let entry = &mut self.folders[pos];
            let changed = entry.1.get(name) != Some(&value);

            if changed && (entry.1.len() < PER_FOLDER || entry.1.contains_key(name)) {
                entry.1.insert(name.to_owned(), value);
                self.dirty = true;
            }

            if pos > 0 {
                let item = self.folders.remove(pos);
                self.folders.insert(0, item);
            }

            return;
        }

        let mut sizes = Sizes::new();
        sizes.insert(name.to_owned(), value);
        self.folders.insert(0, (parent.to_owned(), sizes));
        self.folders.truncate(FOLDERS);
        self.dirty = true;
    }

    /// Records memoized subtree totals returned by a recursive folder scan, capping distinct
    /// parent folders updated per scan so a deep scan cannot flush out recently visited folders.
    pub fn remember_subtrees(&mut self, subtrees: &[(PathBuf, u64, Option<i64>)]) {
        let mut parents: HashSet<&Path> = HashSet::new();

        for (path, bytes, modified) in subtrees {
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                continue;
            };

            if !parents.contains(parent) {
                if parents.len() >= MAX_SUBTREE_PARENTS {
                    continue;
                }

                parents.insert(parent);
            }

            self.remember_one(parent, name, *bytes, *modified);
        }
    }

    pub fn take_load_path(&mut self) -> Option<PathBuf> {
        if self.load_requested {
            return None;
        }

        let path = self.disk_path.clone()?;
        self.load_requested = true;
        Some(path)
    }

    pub fn snapshot_for_save(&self) -> Option<(PathBuf, CachedFolders)> {
        if !self.dirty || self.saving {
            return None;
        }

        let path = self.disk_path.clone()?;
        Some((path, self.folders.clone()))
    }
}
