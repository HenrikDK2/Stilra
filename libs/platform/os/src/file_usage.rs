//! Cancellable logical and allocated size accounting.

use std::{
    fs::{self, Metadata},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// One snapshot of selected items and their descendants.
///
/// ```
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
    /// Scan without following symbolic links. Selected folders are excluded
    /// from the descendant count. Changes report at most ten times per second.
    pub fn scan(
        roots: &[PathBuf],
        stop: &AtomicBool,
        mut progress: impl FnMut(Self),
        mut visit_directory: impl FnMut(&Path),
    ) -> Self {
        let mut usage = Self::default();
        let mut pending = Vec::new();
        let mut last_report = Instant::now();

        for root in roots {
            match fs::symlink_metadata(root) {
                Ok(metadata) => {
                    let count = !metadata.is_dir() || roots.len() > 1;
                    usage.add(root, &metadata, &mut pending, count);
                }
                Err(_) => usage.incomplete = true,
            }
        }

        while let Some(folder) = pending.pop() {
            if stop.load(Ordering::Relaxed) {
                usage.stopped = true;
                break;
            }

            visit_directory(&folder);
            let Ok(entries) = fs::read_dir(folder) else {
                usage.incomplete = true;
                continue;
            };

            for entry in entries {
                if stop.load(Ordering::Relaxed) {
                    usage.stopped = true;
                    return usage;
                }

                match entry.and_then(|entry| Ok((entry.path(), entry.metadata()?))) {
                    Ok((path, metadata)) => usage.add(&path, &metadata, &mut pending, true),
                    Err(_) => usage.incomplete = true,
                }

                if last_report.elapsed() >= Duration::from_millis(100) {
                    progress(usage);
                    last_report = Instant::now();
                }
            }
        }

        usage
    }

    fn add(&mut self, path: &Path, metadata: &Metadata, pending: &mut Vec<PathBuf>, count: bool) {
        self.allocated = self
            .allocated
            .saturating_add(metadata.blocks().saturating_mul(512));

        if metadata.is_dir() {
            self.folders += u64::from(count);
            pending.push(path.to_owned());
        } else {
            self.files += u64::from(count);
            self.bytes = self.bytes.saturating_add(metadata.len());
        }
    }
}
