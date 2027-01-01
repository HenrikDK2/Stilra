//! Watches over the files pinned apps run: which are gone, and which were renamed.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};
use stilra_desktop_launch::looks_like_app_image;

use stilra_sys::inotify::{DirectoryWatch, WatchId};

use crate::{
    open::is_pin,
    pin_record::{self, Identity},
};

/// The result of one [`PinFiles::check`].
#[derive(Default)]
pub struct PinCheck {
    /// Dock keys whose file is gone, with the file.
    pub missing: HashMap<String, PathBuf>,
    /// Dock keys whose file is an AppImage, under any name.
    pub app_images: HashMap<String, PathBuf>,
    /// Directories whose changes can bring a file back or show a rename.
    pub watch: Vec<PathBuf>,
}

/// Follows the pinned files. Every call reads the file system, so it
/// belongs on a worker.
///
/// ```
/// let mut files = stilra_desktop_entries::PinFiles::default();
/// assert!(files.check(&[]).missing.is_empty());
/// ```
#[derive(Default)]
pub struct PinFiles {
    seen: HashMap<String, (PathBuf, Identity)>,
}

impl PinFiles {
    /// Looks at each `(dock key, file)`. A pin whose file was renamed within its
    /// folder, also while Stilra was not running, is pointed at the new name.
    pub fn check(&mut self, targets: &[(String, PathBuf)]) -> PinCheck {
        let mut check = PinCheck::default();

        for (key, target) in targets {
            let found = if is_pin(key) {
                pin_record::locate(key, target)
            } else {
                Identity::of(target).map(|_| target.clone())
            };

            // The nearest existing folder reports the next step of a return.
            let path = found.as_deref().unwrap_or(target);
            if let Some(folder) = path.ancestors().skip(1).find(|folder| folder.is_dir()) {
                check.watch.push(folder.to_owned());
            }

            if let Some((path, identity)) = found.as_ref().zip(Identity::of(path)) {
                self.remember(key, path, identity);
            }

            match found {
                Some(path) if looks_like_app_image(&path) => {
                    check.app_images.insert(key.clone(), path);
                }
                Some(_) => {}
                None => {
                    check.missing.insert(key.clone(), target.clone());
                }
            }
        }

        check.watch.sort_unstable();
        check.watch.dedup();
        check
    }

    /// Keeps the pin's record current, writing only when its file changed.
    fn remember(&mut self, key: &str, path: &Path, identity: Identity) {
        let known = self.seen.get(key);

        if !is_pin(key) || known.is_some_and(|(seen, old)| seen == path && *old == identity) {
            return;
        }

        match pin_record::remember(key, path) {
            Ok(true) => {
                self.seen
                    .insert(key.to_owned(), (path.to_owned(), identity));
            }
            Ok(false) => {}
            Err(error) => {
                stilra_log::warn!("launch", app = key, "Cannot remember the app: {error}");
            }
        }
    }
}

/// [`PinFiles`] with the folder watches that say when to look again.
///
/// ```no_run
/// let mut pins = stilra_desktop_entries::PinWatcher::new();
/// assert!(pins.check(&[]).missing.is_empty());
/// ```
pub struct PinWatcher {
    /// `None` when the system refused one: pins are then checked only on request.
    watch: Option<Arc<DirectoryWatch>>,
    files: PinFiles,
    held: Vec<WatchId>,
}

impl Default for PinWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl PinWatcher {
    #[must_use]
    pub fn new() -> Self {
        let watch = DirectoryWatch::new(&[])
            .map(Arc::new)
            .inspect_err(|error| {
                stilra_log::warn!("launch", "Pinned files are not watched: {error}");
            })
            .ok();

        Self {
            watch,
            files: PinFiles::default(),
            held: Vec::new(),
        }
    }

    /// Readable when a watched folder changed. Drain it, then check again.
    pub fn events(&self) -> Option<Arc<DirectoryWatch>> {
        self.watch.clone()
    }

    /// Checks the targets and moves the watches to them.
    pub fn check(&mut self, targets: &[(String, PathBuf)]) -> PinCheck {
        let check = self.files.check(targets);
        let Some(watch) = &self.watch else {
            return check;
        };

        let held: Vec<_> = check
            .watch
            .iter()
            .filter_map(|folder| match watch.add(folder) {
                Ok(id) => Some(id),
                Err(error) => {
                    stilra_log::warn!("launch", "Cannot watch {}: {error}", folder.display());
                    None
                }
            })
            .collect();

        for old in &self.held {
            // perf-ok: one folder per pin, a handful.
            if !held.contains(old)
                && let Err(error) = watch.remove(*old)
            {
                // The kernel already dropped the watch of a deleted folder.
                stilra_log::debug!("launch", "Cannot unwatch: {error}");
            }
        }

        self.held = held;

        // A folder can change between the check and its watch.
        self.files.check(targets)
    }
}
