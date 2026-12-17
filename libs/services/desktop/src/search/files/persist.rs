//! Saving, loading and re-walking the persisted file-name index.

use std::{collections::HashMap, path::PathBuf};

use super::{FileNames, Name};
use crate::search::{
    cache::State,
    file_cache::{self, Cached, CachedDir},
};

/// Cache bookkeeping, present only while `launcher-index-cache` is on.
pub(super) struct Persist {
    pub(super) roots: Vec<PathBuf>,
    /// State of each indexed directory, taken before it was read.
    pub(super) states: Vec<State>,
    /// Listings to replay while their state holds.
    pub(super) known: HashMap<PathBuf, CachedDir>,
    /// Whether any directory was read from the disk.
    pub(super) read_disk: bool,
    /// Whether the cache file already holds this index.
    pub(super) saved: bool,
}

impl FileNames {
    /// An index walked from `roots` that records directory states for [`Self::save`].
    pub(in crate::search) fn recording(roots: Vec<(PathBuf, bool)>) -> Self {
        Self::walk(roots, true)
    }

    /// The finished index as persisted, `None` until the walk completes or when not recording.
    pub(in crate::search) fn cached(&self) -> Option<Cached> {
        let persist = self.cache.as_ref().filter(|_| self.complete())?;
        let mut dirs: Vec<_> = self
            .directories
            .iter()
            .zip(&persist.states)
            .map(|(path, state)| CachedDir {
                path: path.clone(),
                state: *state,
                entries: Vec::new(),
            })
            .collect();

        for name in &self.indexed {
            dirs[name.directory]
                .entries
                .push((name.original.clone(), name.is_directory));
        }

        Some(Cached { dirs })
    }

    pub(in crate::search) fn save(&self) {
        if let (Some(persist), Some(cached)) = (&self.cache, self.cached()) {
            file_cache::save(&persist.roots, &cached);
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

    /// The persisted index as a finished one, to answer before any walk.
    pub(in crate::search) fn load(roots: &[(PathBuf, bool)]) -> Option<Self> {
        let paths: Vec<_> = roots.iter().map(|(path, _)| path.clone()).collect();

        Self::from_cached(roots, file_cache::load(&paths)?)
    }

    fn from_cached(roots: &[(PathBuf, bool)], cached: Cached) -> Option<Self> {
        let mut names = Self::walk(roots.to_vec(), true);
        names.pending.clear();
        let persist = names.cache.as_mut()?;
        persist.saved = true;

        for dir in cached.dirs {
            persist.states.push(dir.state);
            names.directories.push(dir.path);
            let index = names.directories.len() - 1;
            names.indexed.extend(
                dir.entries
                    .into_iter()
                    .map(|(name, is_directory)| Name::new(index, name, is_directory)),
            );
        }

        Some(names)
    }

    /// Walk again from the persisted listings, reading only directories whose state moved.
    /// `Some` with the fresh index (already saved) when the listing changed.
    pub(in crate::search) fn revalidate(roots: Vec<(PathBuf, bool)>) -> Option<Self> {
        let paths: Vec<_> = roots.iter().map(|(path, _)| path.clone()).collect();
        let (fresh, changed) = Self::rewalk(roots, file_cache::load(&paths)?)?;

        if let Some(persist) = &fresh.cache
            && persist.read_disk
        {
            fresh.save();
        }

        changed.then_some(fresh)
    }

    /// The fresh index and whether its listing differs from `cached`; `None` when no
    /// directory had to be read.
    fn rewalk(roots: Vec<(PathBuf, bool)>, cached: Cached) -> Option<(Self, bool)> {
        let mut fresh = Self::walk(roots, true);
        let persist = fresh.cache.as_mut()?;
        let listing = Cached {
            dirs: cached
                .dirs
                .iter()
                .map(|dir| CachedDir {
                    path: dir.path.clone(),
                    state: dir.state,
                    entries: dir.entries.clone(),
                })
                .collect(),
        };
        persist.known = cached
            .dirs
            .into_iter()
            .map(|dir| (dir.path.clone(), dir))
            .collect();

        while !fresh.complete() {
            fresh.advance(4096);
        }

        let persist = fresh.cache.as_mut()?;
        persist.saved = true;

        if !persist.read_disk {
            return None;
        }

        let changed = !fresh.cached()?.same_listing(&listing);

        Some((fresh, changed))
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
    use crate::search::file_cache::{decode, encode};

    fn listing(names: &FileNames) -> Vec<(PathBuf, String, bool)> {
        names
            .indexed
            .iter()
            .map(|name| {
                (
                    names.directories[name.directory].clone(),
                    name.original.to_string_lossy().into_owned(),
                    name.is_directory,
                )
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
        let paths = vec![root.clone()];
        let first = walk(&root);
        let stored = encode(&paths, &first.cached().unwrap());
        let served = FileNames::from_cached(&roots, decode(&stored, &paths).unwrap()).unwrap();
        assert_eq!(listing(&served), listing(&first));

        // Nothing moved: no directory is read again.
        assert!(FileNames::rewalk(roots.clone(), decode(&stored, &paths).unwrap()).is_none());

        // A new file in a changed directory shows up; unchanged directories replay.
        fs::write(root.join("work/new.txt"), "").unwrap();
        let (fresh, changed) =
            FileNames::rewalk(roots.clone(), decode(&stored, &paths).unwrap()).unwrap();
        assert!(changed);
        assert_eq!(listing(&fresh), listing(&walk(&root)));
        assert!(listing(&fresh).iter().any(|(_, name, _)| name == "new.txt"));

        // Roots that differ never serve the cache.
        assert!(decode(&stored, &[sandbox.join("elsewhere")]).is_none());
    }
}
