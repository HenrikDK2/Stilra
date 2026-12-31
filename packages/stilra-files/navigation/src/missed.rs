//! Changes that arrive while a folder is being listed.
use std::{
    collections::{BTreeSet, HashMap, hash_map::Entry},
    ffi::{OsStr, OsString},
};

use stilra_sys::inotify::WatchId;

use super::{BATCH, Navigation};

/// Folders remembered at once. The one being listed is not known before its listing arrives.
const FOLDERS: usize = 32;

/// What changed during a listing, by folder.
#[derive(Default)]
pub struct Missed {
    /// The changed names; `None` when they cannot say what changed.
    folders: HashMap<WatchId, Option<BTreeSet<OsString>>>,
    /// Some folder's changes were not remembered.
    lost: bool,
}

impl Missed {
    fn note(&mut self, watch: WatchId, name: Option<&OsStr>) {
        let full = self.folders.len() == FOLDERS;
        let names = match self.folders.entry(watch) {
            Entry::Occupied(folder) => folder.into_mut(),
            Entry::Vacant(_) if full => {
                self.lost = true;
                return;
            }
            Entry::Vacant(folder) => folder.insert(Some(BTreeSet::new())),
        };

        match (&mut *names, name) {
            (Some(known), Some(name)) if known.contains(name) => {}
            (Some(known), Some(name)) if known.len() < BATCH => {
                known.insert(name.to_owned());
            }
            _ => *names = None,
        }
    }

    pub fn clear(&mut self) {
        self.folders.clear();
        self.lost = false;
    }

    /// The names changed in the folder of `watch`; `None` when it must be listed again.
    fn take(&mut self, watch: WatchId) -> Option<BTreeSet<OsString>> {
        let names = self.folders.remove(&watch);
        let lost = self.lost;
        self.clear();

        names.unwrap_or_else(|| (!lost).then(BTreeSet::new))
    }
}

impl Navigation {
    /// One change below `watch`: of the folder itself, or of the entry `name`.
    pub fn notice(&mut self, watch: Option<WatchId>, folder: bool, name: Option<&OsStr>) {
        if self.pending.is_some()
            && (name.is_some() || folder)
            && let Some(watch) = watch
        {
            self.during_listing.note(watch, name.filter(|_| !folder));
        }

        if watch != self.watch {
            return;
        }

        if folder {
            self.rescan = true;
        } else if let Some(name) = name {
            self.name_changed(name.to_owned());
        }
    }

    fn name_changed(&mut self, name: OsString) {
        if self.changed.len() < BATCH {
            self.changed.insert(name);
        } else if !self.changed.contains(&name) {
            self.rescan = true;
        }
    }

    /// The folder of `watch` was listed and shown: read what changed meanwhile again. Listing
    /// the folder again would drop the selection, the filter and an open name field, and in a
    /// folder that never rests the next listing would miss something too.
    pub fn catch_up(&mut self) {
        let Some(watch) = self.watch else {
            self.during_listing.clear();
            return;
        };

        match self.during_listing.take(watch) {
            Some(names) => {
                for name in names {
                    self.name_changed(name);
                }
            }
            None => self.rescan = true,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::super::{Direction, Visit};
    use super::*;
    use stilra_os_files::file_tree::Stage;
    use stilra_sys::inotify::DirectoryWatch;

    fn watches(count: usize) -> Vec<WatchId> {
        let stage = Stage::with_prefix(&std::env::temp_dir(), ".files-missed-").unwrap();
        let watch = DirectoryWatch::new(&[]).unwrap();

        (0..count)
            .map(|index| {
                let folder = stage.path().join(index.to_string());
                std::fs::create_dir(&folder).unwrap();
                watch.add(&folder).unwrap()
            })
            .collect()
    }

    /// Folders `a` and `b`; `a` is shown and `b` is being listed.
    fn listing() -> (Navigation, [WatchId; 2]) {
        let ids = watches(2);
        let ids = [ids[0], ids[1]];
        let mut navigation = Navigation::new("a".into());
        navigation.watch = Some(ids[0]);
        navigation.begin(
            2,
            Visit {
                path: "b".into(),
                direction: Direction::Visit,
                start: 0,
                sized: false,
                rescan_before_visit: false,
            },
        );

        (navigation, ids)
    }

    fn shown(navigation: &mut Navigation, watch: WatchId) {
        navigation.watch = Some(watch);
        let visit = navigation.pending.take().unwrap();
        navigation.show(visit);
        navigation.catch_up();
    }

    fn changed(navigation: &Navigation) -> Vec<&OsStr> {
        navigation.changed.iter().map(|name| &**name).collect()
    }

    #[test]
    fn names_changed_during_a_listing_are_read_again_without_a_reload() {
        let (mut navigation, [a, b]) = listing();
        navigation.notice(Some(a), false, Some("old".as_ref()));
        navigation.notice(Some(b), false, Some("download".as_ref()));
        navigation.notice(Some(b), false, Some("download".as_ref()));
        navigation.notice(Some(b), false, Some("new".as_ref()));
        shown(&mut navigation, b);

        assert!(!navigation.rescan);
        assert_eq!(changed(&navigation), ["download", "new"]);

        // A reload of the same folder keeps its watch.
        navigation.changed.clear();
        navigation.begin(
            3,
            Visit {
                path: "b".into(),
                direction: Direction::Reload,
                start: 0,
                sized: false,
                rescan_before_visit: false,
            },
        );
        navigation.notice(Some(b), false, Some("download".as_ref()));
        shown(&mut navigation, b);
        assert!(!navigation.rescan);
        assert_eq!(changed(&navigation), ["download"]);
    }

    #[test]
    fn a_listing_is_repeated_only_when_names_cannot_say_what_changed() {
        // The folder itself changed.
        let (mut navigation, [_, b]) = listing();
        navigation.notice(Some(b), true, None);
        shown(&mut navigation, b);
        assert!(navigation.rescan);

        // Another folder changed too much: this one is complete.
        let (mut navigation, [a, b]) = listing();
        navigation.watch = None;
        for index in 0..=BATCH {
            navigation.notice(Some(a), false, Some(format!("{index}").as_ref()));
        }
        shown(&mut navigation, b);
        assert!(!navigation.rescan);

        // More names than one batch reads.
        let (mut navigation, [_, b]) = listing();
        for index in 0..=BATCH {
            navigation.notice(Some(b), false, Some(format!("{index}").as_ref()));
        }
        shown(&mut navigation, b);
        assert!(navigation.rescan);
        assert!(navigation.changed.len() <= BATCH);
    }

    #[test]
    fn changes_in_many_folders_are_never_forgotten() {
        let (mut navigation, _) = listing();
        let folders = watches(100);

        for &folder in &folders {
            navigation.notice(Some(folder), false, Some("name".as_ref()));
        }

        shown(&mut navigation, folders[99]);

        assert!(navigation.rescan || changed(&navigation) == ["name"]);
    }
}
