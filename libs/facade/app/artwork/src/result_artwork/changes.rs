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
    sibling: Option<String>,
}

impl Changes {
    pub fn new() -> Option<Self> {
        Some(Self {
            watch: DirectoryWatch::new(&[])
                .inspect_err(|error| stilra_app_runtime::log("artwork watch", error))
                .ok()?,
            files: Mutex::default(),
        })
    }

    pub fn observe(&self, path: &Path) {
        let Some(parent) = path.parent() else { return };
        if !allowed(parent, Scope::Local) {
            return;
        }

        let id = match self.watch.add(parent) {
            Ok(id) => id,
            Err(error) => {
                stilra_app_runtime::log("artwork watch", error);
                return;
            }
        };

        let sibling = native_candidate(path)
            .then(|| crate::program_artwork::launcher(path, 64 << 10))
            .flatten()
            .and_then(|entry| entry.icon);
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
            sibling,
        });
        if let Some(old) = retired
            && !files.iter().any(|entry| entry.id == old.id)
        {
            drop(files);
            if let Err(error) = self.watch.remove(old.id)
                && error.kind() != std::io::ErrorKind::InvalidInput
            {
                stilra_app_runtime::log("artwork unwatch", error);
            }
        }
    }

    pub fn drain(&self, mut changed: impl FnMut(&Path)) {
        if let Err(error) = self.watch.drain(|event| {
            let mut files = self.files.lock().unwrap();
            for entry in files.iter_mut().filter(|entry| !entry.invalidated) {
                if event.overflow()
                    || (event.watch == Some(entry.id)
                        && (event.directory_changed()
                            || event.name.is_some_and(|name| {
                                entry.sibling.as_deref().is_some_and(|icon| name == icon)
                                    || related(&entry.path, name)
                            })))
                {
                    // Its cache entry is gone, even if it is now offscreen.
                    // Retire its descriptor on the worker, never in the UI.
                    entry.invalidated = true;
                    changed(&entry.path);
                }
            }
        }) {
            stilra_app_runtime::log("artwork notifications", error);
        }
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

#[test]
fn replacing_named_launcher_icon_invalidates_only_its_program() {
    use crate::program_artwork::{Access, Limits, Lookup};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use stilra_os_files::file_tree::Stage;
    let dir = Stage::with_prefix(&std::env::temp_dir(), ".launcher-icon-").unwrap();
    let path = dir.path().join("example");
    fs::write(&path, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();

    let icon = dir.path().join("brand.png");
    let set_icon = |color| {
        let bytes = stilra_image_encode::Png::encode(&stilra_image_api::Image {
            width: 1,
            height: 1,
            pixels: vec![color],
        })
        .unwrap();
        let staging = dir.path().join("new");
        fs::write(&staging, bytes).unwrap();
        fs::rename(staging, &icon).unwrap();
    };
    set_icon(0xffff0000);
    let mut lookup = Lookup::default();
    let mut pixel = || {
        lookup
            .lookup(&path, (1, 1), Limits::default(), Access::Local, || false)
            .unwrap()
            .tile
            .unwrap()
            .pixels[0]
    };

    fs::write(
        path.with_added_extension("desktop"),
        "[Desktop Entry]\nType=Application\nName=Example\nExec=example\nIcon=brand.png\n",
    )
    .unwrap();
    let changes = Changes::new().unwrap();
    changes.observe(&path);
    changes.observe(&dir.path().join("another"));
    assert_eq!(pixel(), 0xffff0000);

    set_icon(0xff00ff00);
    let mut hits = Vec::new();
    changes.drain(|file| hits.push(file.to_owned()));
    assert_eq!(hits.as_slice(), std::slice::from_ref(&path));
    assert_eq!(pixel(), 0xff00ff00);
}
