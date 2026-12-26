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
            let names = names.map(|name| (name.original(), name.kind()));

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

            while let Some((place, kind)) = entries.next(index.names.stored()) {
                index.names.push_stored(place, kind);
            }
        }

        Some(index)
    }

    pub(in crate::search) fn current(roots: &[(PathBuf, bool)], stored: &[u8]) -> bool {
        unchanged(roots, stored) == Some(true)
    }

    /// `Some` with a fresh index, already saved, when the disk no longer matches `stored`.
    pub(in crate::search) fn revalidate(
        roots: Vec<(PathBuf, bool)>,
        stored: Arc<Vec<u8>>,
    ) -> Option<Self> {
        if Self::current(&roots, &stored) {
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
        let dirs = file_cache::decode(&stored, &roots)?;
        let mut index = Self::recording(roots);
        let persist = index.cache.as_mut()?;
        let count = dirs.iter().map(|dir| dir.entries.len()).sum();
        persist.saved = true;
        index.names = Names::over(stored, count);

        Some((index, dirs))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsStr,
        fs,
        os::unix::ffi::OsStrExt,
        path::Path,
        time::{Duration, SystemTime},
    };

    use stilra_test::Sandbox;

    use super::*;
    use crate::path_search::EntryKind;

    #[test]
    fn warm_load_checks_every_native_component() {
        let root = PathBuf::from("/home/work");
        let roots = vec![(root.clone(), true)];
        let state = State::Unsettled;
        let native = OsStr::from_bytes(b"native\xff");
        let cache = |names: &[(&OsStr, EntryKind)]| {
            let directory = (root.as_path(), &state, names.iter().copied());
            Arc::new(file_cache::encode(
                std::slice::from_ref(&root),
                std::iter::once(directory),
            ))
        };
        for invalid in [b"".as_slice(), b".", b"..", b"part/name", b"nul\0name"] {
            let stored = cache(&[
                (native, EntryKind::Link),
                (OsStr::from_bytes(invalid), EntryKind::File),
            ]);
            assert!(FileNames::load(roots.clone(), stored).is_none());
        }

        let loaded = FileNames::load(roots, cache(&[(native, EntryKind::Link)])).unwrap();
        let row = loaded.names.range(0..loaded.len()).next().unwrap();
        assert_eq!(row.original(), native);
        assert_eq!(row.kind(), EntryKind::Link);
    }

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
    fn a_ready_cache_contains_the_known_deep_result_and_rejects_missing_data() {
        let sandbox = Sandbox::new("search-cache-ready");
        let deep = sandbox.create_dir("home/one/two");
        let needle = deep.join("needle-target.txt");
        fs::write(&needle, b"here").unwrap();
        for dir in ["home/one/two", "home/one", "home"] {
            age(&sandbox.join(dir));
        }

        let home = sandbox.join("home");
        let roots = vec![(home.clone(), true)];
        assert!(!FileNames::current(&roots, &[]));
        let blob = Arc::new(walk(&home).encoded().unwrap());
        assert!(FileNames::current(&roots, &blob));
        let loaded = FileNames::load(roots, blob).unwrap();
        let scores = crate::search::Scores::default();
        let mut ranked = crate::search::Ranked::new(8, &scores);
        loaded.matches(
            0..loaded.len(),
            &crate::search::Query::new("needle-target"),
            &mut ranked,
        );
        assert!(ranked.paths().any(|row| row.path == needle));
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

#[cfg(test)]
#[test]
fn overlapping_steam_library_is_visited_once_cold_and_warm() {
    use std::{
        fs,
        time::{Duration, SystemTime},
    };
    use stilra_test::Sandbox;

    let sandbox = Sandbox::new("search-steam-roots");
    let home = sandbox.create_dir("home");
    let nested = sandbox.create_dir("home/games/common");
    let separate = sandbox.create_dir("elsewhere/common");
    for root in [&nested, &separate] {
        fs::create_dir(root.join("game-needle")).unwrap();
        fs::File::open(root)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
    }

    let roots = FileNames::scoped_roots(Some(home), vec![nested.clone(), separate.clone()]);
    let mut cold = FileNames::recording(roots.clone());
    while !cold.complete() {
        cold.advance(8);
    }

    let warm = FileNames::load(roots, Arc::new(cold.encoded().unwrap())).unwrap();
    for listing in [&cold, &warm] {
        for path in [&nested, &separate] {
            assert_eq!(
                listing
                    .directories
                    .iter()
                    .filter(|dir| &dir.path == path)
                    .count(),
                1
            );
        }

        let scores = crate::search::Scores::default();
        let mut ranked = crate::search::Ranked::new(8, &scores);
        listing.matches(
            0..listing.len(),
            &crate::search::Query::new("game-needle"),
            &mut ranked,
        );
        assert_eq!(ranked.paths().count(), 2);
    }
}
