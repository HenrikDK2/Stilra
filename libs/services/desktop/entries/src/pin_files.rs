//! Watches over the files pinned apps run: which are gone, and which were renamed.

use std::{
    collections::HashMap,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Arc,
};

use stilra_sys::inotify::{DirectoryWatch, WatchId};

use crate::{open::is_pin, pin};

/// What survives a rename and tells a renamed file from a new one.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    device: u64,
    inode: u64,
    bytes: u64,
    modified: (i64, i64),
}

impl Identity {
    fn of(path: &Path) -> Option<Self> {
        let info = fs::metadata(path).ok()?;

        info.is_file().then(|| Self {
            device: info.dev(),
            inode: info.ino(),
            bytes: info.len(),
            modified: (info.mtime(), info.mtime_nsec()),
        })
    }
}

/// The result of one [`PinFiles::check`].
#[derive(Default)]
pub struct PinCheck {
    /// Dock keys whose file is gone, with the file.
    pub missing: HashMap<String, PathBuf>,
    /// Directories whose changes can bring a file back or show a rename.
    pub watch: Vec<PathBuf>,
}

/// Remembers the pinned files seen so far. Every call reads the file system, so it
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
    /// Looks at each `(dock key, file)`. A pin renamed within its folder while
    /// Stilra watched is pointed at the new name.
    pub fn check(&mut self, targets: &[(String, PathBuf)]) -> PinCheck {
        let mut check = PinCheck::default();

        for (key, path) in targets {
            // The nearest existing folder reports the next step of a return.
            if let Some(folder) = path.ancestors().skip(1).find(|folder| folder.is_dir()) {
                check.watch.push(folder.to_owned());
            }

            if let Some(identity) = Identity::of(path) {
                self.seen.insert(key.clone(), (path.clone(), identity));
            } else if !self.follow(key, path) {
                check.missing.insert(key.clone(), path.clone());
            }
        }

        check.watch.sort_unstable();
        check.watch.dedup();
        check
    }

    fn follow(&mut self, key: &str, path: &Path) -> bool {
        let Some((seen, identity)) = self.seen.get(key) else {
            return false;
        };

        if seen != path || !is_pin(key) {
            return false;
        }

        let Some(renamed) = path
            .parent()
            .and_then(|folder| renamed_in(folder, *identity))
        else {
            return false;
        };

        if let Err(error) = pin::retarget(key, path, &renamed) {
            stilra_log::warn!(
                "launch",
                app = key,
                "Cannot follow the renamed app: {error}"
            );
            return false;
        }

        let identity = *identity;
        self.seen.insert(key.to_owned(), (renamed, identity));
        true
    }
}

/// [`PinFiles`] with the folder watches that say when to look again.
///
/// ```no_run
/// let mut pins = stilra_desktop_entries::PinWatcher::new()?;
/// let missing = pins.check(&[]);
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct PinWatcher {
    watch: Arc<DirectoryWatch>,
    files: PinFiles,
    held: Vec<WatchId>,
}

impl PinWatcher {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            watch: Arc::new(DirectoryWatch::new(&[])?),
            files: PinFiles::default(),
            held: Vec::new(),
        })
    }

    /// Readable when a watched folder changed. Drain it, then check again.
    pub fn events(&self) -> Arc<DirectoryWatch> {
        self.watch.clone()
    }

    /// Checks the targets, moves the watches to them and returns the missing ones.
    pub fn check(&mut self, targets: &[(String, PathBuf)]) -> HashMap<String, PathBuf> {
        let check = self.files.check(targets);
        let held: Vec<_> = check
            .watch
            .iter()
            .filter_map(|folder| match self.watch.add(folder) {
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
                && let Err(error) = self.watch.remove(*old)
            {
                // The kernel already dropped the watch of a deleted folder.
                stilra_log::debug!("launch", "Cannot unwatch: {error}");
            }
        }

        self.held = held;

        // A folder can change between the check and its watch.
        self.files.check(targets).missing
    }
}

fn renamed_in(folder: &Path, identity: Identity) -> Option<PathBuf> {
    let listing = fs::read_dir(folder).ok()?;

    listing.flatten().map(|entry| entry.path()).find(|path| {
        // An updater keeps the old file aside under these names; that is not a rename.
        let aside = path.to_str().is_none_or(|name| {
            [".bak", ".old", ".zs-old", "~"]
                .iter()
                .any(|end| name.ends_with(end))
        });

        !aside && Identity::of(path) == Some(identity)
    })
}
