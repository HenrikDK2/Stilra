//! One nonblocking watch source per popup. Directory watches survive atomic
//! replacement. Install them on the artwork worker, before reading any pixels.

use std::{
    collections::VecDeque,
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::Mutex,
};
use stilra_sys::inotify::{DirectoryWatch, WatchId};

use crate::program_artwork::{Scope, allowed, native_candidate};

pub(super) struct Changes {
    pub watch: DirectoryWatch,
    files: Mutex<VecDeque<Observed>>,
}

struct Observed {
    path: PathBuf,
    id: WatchId,
    invalidated: bool,
}

impl Changes {
    pub fn new() -> Option<Self> {
        Some(Self {
            watch: DirectoryWatch::new(&[]).ok()?,
            files: Mutex::default(),
        })
    }

    pub fn observe(&self, path: &Path) {
        let Some(parent) = path.parent() else { return };
        if !allowed(parent, Scope::Local) {
            return;
        }
        let Ok(id) = self.watch.add(parent) else {
            return;
        };
        let mut files = self.files.lock().unwrap();
        // A replaced source rejoins the back of the artwork FIFO. Keeping
        // its old slot here would evict unrelated, still-cached files.
        let retired = files
            .iter()
            .position(|entry| entry.path == path)
            .or_else(|| files.iter().position(|entry| entry.invalidated))
            .or_else(|| (files.len() == super::CACHE_CAPACITY).then_some(0))
            .and_then(|index| files.remove(index));
        files.push_back(Observed {
            path: path.to_owned(),
            id,
            invalidated: false,
        });
        if let Some(old) = retired
            && !files.iter().any(|entry| entry.id == old.id)
        {
            drop(files);
            let _ = self.watch.remove(old.id);
        }
    }

    pub fn drain(&self, mut changed: impl FnMut(&Path)) {
        let _ = self.watch.drain(|event| {
            let mut files = self.files.lock().unwrap();
            for entry in files.iter_mut().filter(|entry| !entry.invalidated) {
                if event.overflow()
                    || (event.watch == Some(entry.id)
                        && (event.directory_changed()
                            || event.name.is_some_and(|name| related(&entry.path, name))))
                {
                    // Its cache entry is gone, even if it is now offscreen.
                    // Retire its descriptor on the worker, never in the UI.
                    entry.invalidated = true;
                    changed(&entry.path);
                }
            }
        });
    }
}

fn related(path: &Path, name: &OsStr) -> bool {
    if path.file_name() == Some(name) {
        return true;
    }
    let file = Path::new(name);
    file.file_stem() == path.file_name()
        && matches!(
            file.extension().and_then(OsStr::to_str),
            Some("png" | "ico" | "svg" | "desktop")
        )
        && native_candidate(path)
}

#[test]
fn replacing_one_result_repeatedly_keeps_the_other_directory_watched() {
    use std::fs;
    use stilra_os_files::file_tree::Stage;

    let dir = Stage::with_prefix(&std::env::temp_dir(), ".seek-replace-").unwrap();
    let a = dir.path().join("stable");
    let other = dir.path().join("other");
    fs::create_dir(&other).unwrap();
    let b = other.join("changed");
    let staging = other.join("staging");
    fs::write(&a, "start").unwrap();
    let changes = Changes::new().unwrap();
    changes.observe(&a);
    for _ in 0..=super::CACHE_CAPACITY {
        changes.observe(&b);
        fs::write(&staging, "replacement").unwrap();
        fs::rename(&staging, &b).unwrap();
        let mut hits = Vec::new();
        changes.drain(|p| hits.push(p.to_owned()));
        assert_eq!(hits.as_slice(), std::slice::from_ref(&b));
    }
    assert_eq!(changes.files.lock().unwrap().len(), 2);
    // Leave B invalidated offscreen, then fill every free cache slot.
    for index in 1..super::CACHE_CAPACITY {
        changes.observe(&other.join(index.to_string()));
    }
    assert_eq!(changes.files.lock().unwrap().len(), super::CACHE_CAPACITY);
    fs::write(&a, "updated").unwrap();
    let mut hits = Vec::new();
    changes.drain(|p| hits.push(p.to_owned()));
    assert_eq!(hits, [a]);
}
