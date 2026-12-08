use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
};

use files_core::Entries;

/// Folders whose measured subfolder sizes stay remembered.
const FOLDERS: usize = 32;
/// Remembered subfolders per folder.
const PER_FOLDER: usize = 16_384;

type Sizes = HashMap<OsString, (u64, Option<i64>)>;

/// Measured subfolder sizes of recently visited folders, newest first. An entry is reused
/// only while the subfolder's modification time is unchanged, so revisiting a folder shows
/// its size order on the first frame.
///
/// ```ignore
/// let mut cache = SizeCache::default();
/// cache.remember(Path::new("/home"), &entries);
/// let known = cache.known(Path::new("/home"));
/// ```
#[derive(Default)]
pub(in crate::app) struct SizeCache {
    folders: Vec<(PathBuf, Sizes)>,
}

impl SizeCache {
    pub fn known(&self, folder: &Path) -> Sizes {
        self.folders
            .iter()
            .find(|(path, _)| path == folder)
            .map(|(_, sizes)| sizes.clone())
            .unwrap_or_default()
    }

    pub fn forget(&mut self, folder: &Path) {
        self.folders.retain(|(path, _)| path != folder);
    }

    /// Stores every measured subfolder of `entries`, the listing of `folder`.
    pub fn remember(&mut self, folder: &Path, entries: &Entries) {
        let mut sizes = Sizes::new();

        for (_, id) in entries.indexed_from(0) {
            let (Some(name), Some(bytes)) = (entries.name(id), entries.size(id)) else {
                continue;
            };

            if sizes.len() < PER_FOLDER
                && entries.kind(id).is_some_and(files_core::Kind::is_directory)
                && !entries.needs_directory_size(id)
            {
                sizes.insert(name.to_owned(), (bytes, entries.modified(id)));
            }
        }

        if sizes.is_empty() {
            return;
        }

        self.forget(folder);
        self.folders.insert(0, (folder.to_owned(), sizes));
        self.folders.truncate(FOLDERS);
    }
}
