//! Cancellable logical and allocated size accounting.

use std::{
    fs::{self, Metadata},
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

struct Folder {
    path: PathBuf,
    device: u64,
    inode: u64,
}

impl Folder {
    fn entries(&self) -> Option<fs::ReadDir> {
        let directory = stilra_sys::fs::open_directory(&self.path).ok()?;
        let metadata = directory.metadata().ok()?;

        if (metadata.dev(), metadata.ino()) != (self.device, self.inode) {
            return None;
        }

        // Keep enumeration on the verified inode if the original path is replaced.
        fs::read_dir(format!("/proc/self/fd/{}", directory.as_raw_fd())).ok()
    }
}

/// One snapshot of selected items and their descendants.
///
/// ```text
/// let count = stilra_os::file_usage::Usage::default();
/// assert_eq!(count.bytes, 0);
/// ```
#[derive(Clone, Copy, Default)]
pub struct Usage {
    pub bytes: u64,
    pub allocated: u64,
    pub files: u64,
    pub folders: u64,
    pub incomplete: bool,
    pub stopped: bool,
}

impl Usage {
    /// Return a complete directory's logical size, or None after an error or cancellation.
    pub fn directory_bytes(path: PathBuf, stop: &AtomicBool) -> Option<u64> {
        if stop.load(Ordering::Relaxed) {
            return None;
        }

        let metadata = fs::symlink_metadata(&path).ok().filter(Metadata::is_dir)?;
        let mut usage = Self::default();
        let mut folders = Vec::new();
        usage.add(|| path, &metadata, &mut folders, false);
        usage.walk(folders, stop, |_| {}, |_| {});

        (!usage.incomplete && !usage.stopped).then_some(usage.bytes)
    }

    /// Scan without following symbolic links. Selected folders are excluded
    /// from the descendant count. Changes report at most ten times per second.
    pub fn scan(
        roots: &[PathBuf],
        stop: &AtomicBool,
        progress: impl FnMut(Self),
        visit_directory: impl FnMut(&Path),
    ) -> Self {
        let mut usage = Self::default();
        let mut pending = Vec::new();

        for root in roots {
            if stop.load(Ordering::Relaxed) {
                usage.stopped = true;
                return usage;
            }

            match fs::symlink_metadata(root) {
                Ok(metadata) => {
                    let count = !metadata.is_dir() || roots.len() > 1;
                    usage.add(|| root.clone(), &metadata, &mut pending, count);
                }
                Err(_) => usage.incomplete = true,
            }
        }

        usage.walk(pending, stop, progress, visit_directory);
        usage
    }

    fn walk(
        &mut self,
        mut pending: Vec<Folder>,
        stop: &AtomicBool,
        mut progress: impl FnMut(Self),
        mut visit_directory: impl FnMut(&Path),
    ) {
        let mut last_report = Instant::now();

        while let Some(folder) = pending.pop() {
            if stop.load(Ordering::Relaxed) {
                self.stopped = true;
                break;
            }

            visit_directory(&folder.path);
            let Some(entries) = folder.entries() else {
                self.incomplete = true;
                continue;
            };

            for entry in entries {
                if stop.load(Ordering::Relaxed) {
                    self.stopped = true;
                    return;
                }

                match entry.and_then(|entry| Ok((entry.metadata()?, entry))) {
                    Ok((metadata, entry)) => self.add(
                        || folder.path.join(entry.file_name()),
                        &metadata,
                        &mut pending,
                        true,
                    ),
                    Err(_) => self.incomplete = true,
                }

                if last_report.elapsed() >= Duration::from_millis(100) {
                    progress(*self);
                    last_report = Instant::now();
                }
            }
        }
    }

    fn add(
        &mut self,
        path: impl FnOnce() -> PathBuf,
        metadata: &Metadata,
        pending: &mut Vec<Folder>,
        count: bool,
    ) {
        self.allocated = self
            .allocated
            .saturating_add(metadata.blocks().saturating_mul(512));

        if metadata.is_dir() {
            self.folders += u64::from(count);
            pending.push(Folder {
                path: path(),
                device: metadata.dev(),
                inode: metadata.ino(),
            });
        } else {
            self.files += u64::from(count);
            self.bytes = self.bytes.saturating_add(metadata.len());
        }
    }
}
