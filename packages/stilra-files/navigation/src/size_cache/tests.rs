#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use files_core::{Entries, Kind};

use super::SizeCache;

#[test]
fn remember_merges_measured_subfolders_and_preserves_cached_unmeasured_siblings() {
    let mut cache = SizeCache::default();
    let parent = Path::new("/home/user/work");

    for index in 0..5 {
        let name = format!("dir-{index}");
        cache.remember_one(
            parent,
            OsStr::new(&name),
            (index + 1) as u64 * 100,
            Some(50),
        );
    }

    // Revisit: all 5 exist (dir-0..dir-4), plus dir-5 was deleted before; only dir-0 finished.
    let mut entries = Entries::default();

    for index in 0..5 {
        let name = format!("dir-{index}");
        let id = entries.push(name.as_ref(), Kind::Directory).unwrap();
        entries.set_metadata(id, 0, Some(50));

        if index == 0 {
            entries.set_directory_size(id, Some(999));
        } else {
            entries.estimate_directory_size(id, (index + 1) as u64 * 100);
        }
    }

    // Leave the folder while dir-1..dir-4 are still unmeasured.
    cache.remember(parent, &entries);
    assert!(cache.has_folder(parent));
    assert!(!cache.has_folder(Path::new("/home/user/uncached")));
    let known = cache.known(parent);
    assert_eq!(known.len(), 5);
    assert_eq!(known.get(OsStr::new("dir-0")), Some(&(999, Some(50))));
    assert_eq!(known.get(OsStr::new("dir-1")), Some(&(200, Some(50))));
    assert_eq!(known.get(OsStr::new("dir-4")), Some(&(500, Some(50))));

    // Removing dir-4 from the listing prunes it on remember.
    let mut pruned = Entries::default();

    for index in 0..4 {
        let name = format!("dir-{index}");
        let id = pruned.push(name.as_ref(), Kind::Directory).unwrap();
        pruned.set_metadata(id, 0, Some(50));
    }

    cache.remember(parent, &pruned);
    let after = cache.known(parent);
    assert_eq!(after.len(), 4);
    assert!(!after.contains_key(OsStr::new("dir-4")));
}

#[test]
fn remember_subtrees_caps_parents_and_does_not_evict_current_folder() {
    let mut cache = SizeCache::default();
    let current = Path::new("/home/user/current");
    cache.remember_one(current, OsStr::new("project"), 5_000, Some(10));

    // Feed 200 distinct subtree parents (exceeding both MAX_SUBTREE_PARENTS and FOLDERS).
    let subtrees: Vec<_> = (0..200)
        .map(|index| {
            (
                PathBuf::from(format!("/home/user/current/project/p{index:03}/leaf")),
                100 + index as u64,
                Some(20),
            )
        })
        .collect();

    cache.remember_subtrees(&subtrees);
    // Recording `current` after `remember_subtrees` keeps `current` at slot 0.
    cache.remember_one(current, OsStr::new("project"), 5_000, Some(10));

    assert_eq!(
        cache.known(current).get(OsStr::new("project")),
        Some(&(5_000, Some(10)))
    );
    assert_eq!(
        cache
            .known(Path::new("/home/user/current/project/p000"))
            .get(OsStr::new("leaf")),
        Some(&(100, Some(20)))
    );
    assert!(
        cache
            .known(Path::new("/home/user/current/project/p199"))
            .is_empty()
    );
}

#[test]
fn merge_loaded_preserves_fresher_memory_entries_and_forget_marks_dirty() {
    let mut cache = SizeCache::default();
    cache.remember_one(Path::new("/work"), OsStr::new("fresh"), 888, Some(200));

    let mut disk_work = HashMap::new();
    disk_work.insert(OsString::from("fresh"), (111, Some(100)));
    disk_work.insert(OsString::from("older"), (222, Some(100)));

    let mut disk_other = HashMap::new();
    disk_other.insert(OsString::from("docs"), (333, None));

    cache.merge_loaded(vec![
        (PathBuf::from("/work"), disk_work),
        (PathBuf::from("/other"), disk_other),
    ]);

    let work = cache.known(Path::new("/work"));
    assert_eq!(work.get(OsStr::new("fresh")), Some(&(888, Some(200))));
    assert_eq!(work.get(OsStr::new("older")), Some(&(222, Some(100))));
    assert_eq!(
        cache.known(Path::new("/other")).get(OsStr::new("docs")),
        Some(&(333, None))
    );

    cache.forget(Path::new("/work"));
    assert!(cache.known(Path::new("/work")).is_empty());
}
