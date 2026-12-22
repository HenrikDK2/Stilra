//! Saving, loading and re-walking the persisted file-name index.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use super::{FileNames, Names, unchanged::unchanged};
use crate::search::{
    cache::State,
    file_cache::{self, Entries, StoredDir},
};

/// Cache bookkeeping, present only while `launcher-index-cache` is on.
pub(super) struct Persist {
    pub(super) roots: Vec<PathBuf>,
    /// State of each indexed directory, taken before it was read.
    pub(super) states: Vec<State>,
    /// Listings to replay while their state holds.
    pub(super) known: HashMap<PathBuf, (State, Entries)>,
    /// Whether the cache file already holds this index.
    pub(super) saved: bool,
}

impl FileNames {
    /// An index walked from `roots` that records directory states for [`Self::save`].
    pub(in crate::search) fn recording(roots: Vec<(PathBuf, bool)>) -> Self {
        Self::walk(roots, true)
    }

    /// The finished index as persisted, `None` until the walk completes or when not recording.
    pub(in crate::search) fn encoded(&self) -> Option<Vec<u8>> {
        let persist = self.cache.as_ref().filter(|_| self.complete())?;
        let dirs = self.directories.iter().zip(&persist.states).enumerate();
        let dirs = dirs.map(|(index, (directory, state))| {
            let names = self.names.range(self.names_in(index));
            let names = names.map(|name| (name.original(), name.is_directory()));

            (directory.path.as_path(), state, names)
        });

        Some(file_cache::encode(&persist.roots, dirs))
    }

    pub(in crate::search) fn save(&self) {
        if let Some(blob) = self.encoded() {
            file_cache::save(&blob);
        }
    }

    /// Persist a recorded walk the first time it completes.
    pub(in crate::search) fn save_once(&mut self) {
        if !self.complete() {
            return;
        }

        if self
            .cache
            .as_mut()
            .is_some_and(|persist| !std::mem::replace(&mut persist.saved, true))
        {
            self.save();
        }
    }

    /// The bytes of the persisted index, for [`Self::load`] and [`Self::revalidate`].
    pub(in crate::search) fn stored() -> Option<Arc<Vec<u8>>> {
        file_cache::read().map(Arc::new)
    }

    /// The persisted index as a finished one, to answer before any walk.
    pub(in crate::search) fn load(
        roots: Vec<(PathBuf, bool)>,
        stored: Arc<Vec<u8>>,
    ) -> Option<Self> {
        let (mut index, dirs) = Self::over(roots, stored)?;
        index.pending.clear();

        for StoredDir {
            path,
            state,
            mut entries,
        } in dirs
        {
            index.cache.as_mut()?.states.push(state);
            index.enter(path);

            while let Some((place, is_directory)) = entries.next(index.names.stored()) {
                index.names.push_stored(place, is_directory);
            }
        }

        Some(index)
    }

    /// `Some` with a fresh index, already saved, when the disk no longer matches `stored`.
    pub(in crate::search) fn revalidate(
        roots: Vec<(PathBuf, bool)>,
        stored: Arc<Vec<u8>>,
    ) -> Option<Self> {
        if unchanged(&roots, &stored)? {
            return None;
        }

        let fresh = Self::rewalk(roots, stored)?;
        fresh.save();

        Some(fresh)
    }

    /// Walk again from the stored listings, reading only directories whose state moved.
    fn rewalk(roots: Vec<(PathBuf, bool)>, stored: Arc<Vec<u8>>) -> Option<Self> {
        let (mut fresh, dirs) = Self::over(roots, stored)?;
        let known = dirs
            .into_iter()
            .map(|dir| (dir.path, (dir.state, dir.entries)));
        fresh.cache.as_mut()?.known = known.collect();

        while !fresh.complete() {
            fresh.advance(4096);
        }

        Some(fresh)
    }

    /// An empty index that uses names in `stored`, and the directories listed there.
    fn over(roots: Vec<(PathBuf, bool)>, stored: Arc<Vec<u8>>) -> Option<(Self, Vec<StoredDir>)> {
        let mut index = Self::recording(roots);
        let persist = index.cache.as_mut()?;
        let dirs = file_cache::decode(&stored, &persist.roots)?;
        let count = dirs.iter().map(|dir| dir.entries.len()).sum();
        persist.saved = true;
        index.names = Names::over(stored, count);

        Some((index, dirs))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::Path,
        time::{Duration, SystemTime},
    };

    use stilra_test::Sandbox;

    use super::*;

    fn listing(names: &FileNames) -> Vec<(PathBuf, String, bool)> {
        let directories = names.directories.iter().enumerate();
        directories
            .flat_map(|(index, directory)| {
                let names = names.names.range(names.names_in(index));
                names.map(|name| (directory.path.clone(), name))
            })
            .map(|(path, name)| {
                let text = name.original().to_string_lossy().into_owned();
                (path, text, name.is_directory())
            })
            .collect()
    }

    fn walk(root: &Path) -> FileNames {
        let mut names = FileNames::recording(vec![(root.to_path_buf(), true)]);
        while !names.complete() {
            names.advance(64);
        }
        names
    }

    fn age(path: &Path) {
        let old = SystemTime::now() - Duration::from_secs(3600);
        fs::File::open(path).unwrap().set_modified(old).unwrap();
    }

    #[test]
    fn replayed_walk_equals_a_fresh_scan_after_changes() {
        let sandbox = Sandbox::new("file-index");
        let root = sandbox.create_dir("home");
        sandbox.create_dir("home/work/deep");
        fs::write(root.join("a.txt"), "").unwrap();
        fs::write(root.join("work/b.txt"), "").unwrap();
        fs::write(root.join("work/deep/c.txt"), "").unwrap();
        for dir in ["home/work/deep", "home/work", "home"] {
            age(&sandbox.join(dir));
        }

        let roots = vec![(root.clone(), true)];
        let first = walk(&root);
        let stored = Arc::new(first.encoded().unwrap());
        let served = FileNames::load(roots.clone(), stored.clone()).unwrap();
        assert_eq!(listing(&served), listing(&first));

        // A new file in a changed directory shows up; unchanged directories replay.
        fs::write(root.join("work/new.txt"), "").unwrap();
        assert_eq!(unchanged(&roots, &stored), Some(false));
        let fresh = FileNames::rewalk(roots, stored.clone()).unwrap();
        assert_eq!(listing(&fresh), listing(&walk(&root)));
        assert!(listing(&fresh).iter().any(|(_, name, _)| name == "new.txt"));

        // Roots that differ never serve the cache.
        let elsewhere = vec![(sandbox.join("elsewhere"), true)];
        assert!(FileNames::load(elsewhere, stored).is_none());
    }
}
