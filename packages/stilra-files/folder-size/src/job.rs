//! Shared per-scan state, root descriptor ownership, hardlink dedup, and subtree tracking.

use std::{
    collections::HashSet,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering},
    },
};

/// Maximum tracked subtrees (depth 1..=2) returned per folder scan.
const MAX_SUBTREES: usize = 256;
const UNKNOWN_MTIME: i64 = i64::MIN;

pub(super) type AncestorIds = [Option<usize>; 2];

struct TrackedSubtree {
    path: PathBuf,
    modified: Option<i64>,
    bytes: Arc<AtomicU64>,
    skipped: AtomicBool,
}

/// Shared state for one recursive folder scan (either pooled or standalone).
pub(super) struct ScanJob {
    pub generation: u64,
    pub id: u32,
    pub root_path: PathBuf,
    root_fd: OnceLock<OwnedFd>,
    root_modified: AtomicI64,
    device: AtomicU64,
    seen_inodes: Mutex<HashSet<((u32, u32), u64)>>,
    pub total_bytes: AtomicU64,
    subtrees: Mutex<Vec<TrackedSubtree>>,
    pub discovered_dirs: AtomicUsize,
    pub remaining: AtomicUsize,
    pub failed: AtomicBool,
    track_subtrees: bool,
    background: bool,
    progress_interval_ns: u64,
    last_progress_ns: AtomicU64,
    last_reported_bytes: AtomicU64,
}

impl ScanJob {
    pub(super) fn new(
        generation: u64,
        id: u32,
        root_path: PathBuf,
        track_subtrees: bool,
        progress_interval_ns: u64,
        background: bool,
    ) -> Self {
        let last_progress_ns = if progress_interval_ns > 0 {
            stilra_sys::time::monotonic_ns()
        } else {
            0
        };

        Self {
            generation,
            id,
            root_path,
            root_fd: OnceLock::new(),
            root_modified: AtomicI64::new(UNKNOWN_MTIME),
            device: AtomicU64::new(0),
            seen_inodes: Mutex::new(HashSet::new()),
            total_bytes: AtomicU64::new(0),
            subtrees: Mutex::new(Vec::new()),
            discovered_dirs: AtomicUsize::new(0),
            remaining: AtomicUsize::new(1),
            failed: AtomicBool::new(false),
            track_subtrees,
            background,
            progress_interval_ns,
            last_progress_ns: AtomicU64::new(last_progress_ns),
            last_reported_bytes: AtomicU64::new(0),
        }
    }

    #[inline]
    pub(super) fn is_tiny(&self) -> bool {
        self.discovered_dirs.load(Ordering::Relaxed) <= 8
    }

    #[inline]
    pub(super) fn is_background(&self) -> bool {
        self.background
    }

    /// Returns the current atomic running byte total when at least `progress_interval_ns`
    /// has elapsed since the previous interim update and the byte count has advanced.
    #[inline]
    pub(super) fn take_progress_update(&self) -> Option<u64> {
        if self.progress_interval_ns == 0 || self.failed.load(Ordering::Relaxed) {
            return None;
        }

        let bytes = self.total_bytes.load(Ordering::Relaxed);
        if bytes == 0 || bytes == self.last_reported_bytes.load(Ordering::Relaxed) {
            return None;
        }

        let last = self.last_progress_ns.load(Ordering::Relaxed);
        let now = stilra_sys::time::monotonic_ns();
        if now.saturating_sub(last) < self.progress_interval_ns {
            return None;
        }

        self.last_progress_ns
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .ok()?;
        self.last_reported_bytes.store(bytes, Ordering::Relaxed);
        Some(bytes)
    }

    pub(super) fn set_root(&self, fd: OwnedFd, dev: (u32, u32), modified: Option<i64>) {
        let packed = (u64::from(dev.0) << 32) | u64::from(dev.1);
        self.device.store(packed, Ordering::Relaxed);
        self.root_modified
            .store(modified.unwrap_or(UNKNOWN_MTIME), Ordering::Relaxed);
        if self.root_fd.set(fd).is_err() {
            stilra_log::debug!("files-size", "root_fd already initialized for scan job");
        }
    }

    pub(super) fn root_fd(&self) -> Option<BorrowedFd<'_>> {
        self.root_fd.get().map(AsFd::as_fd)
    }

    pub(super) fn root_modified(&self) -> Option<i64> {
        let value = self.root_modified.load(Ordering::Relaxed);
        (value != UNKNOWN_MTIME).then_some(value)
    }

    pub(super) fn device(&self) -> (u32, u32) {
        let packed = self.device.load(Ordering::Relaxed);
        ((packed >> 32) as u32, packed as u32)
    }

    pub(super) fn record_hardlink(&self, dev: (u32, u32), ino: u64) -> bool {
        let Ok(mut seen) = self.seen_inodes.lock() else {
            return false;
        };

        seen.insert((dev, ino))
    }

    /// Marks every tracked ancestor subtree in `ids` as tainted so partial or deduplicated
    /// subtrees are never emitted into the folder size cache.
    pub(super) fn taint_ancestors(&self, ids: AncestorIds) {
        if !self.track_subtrees || ids.iter().all(Option::is_none) {
            return;
        }

        let Ok(subtrees) = self.subtrees.lock() else {
            return;
        };

        for index in ids.into_iter().flatten() {
            if let Some(entry) = subtrees.get(index) {
                entry.skipped.store(true, Ordering::Relaxed);
            }
        }
    }

    pub(super) fn register_subtree(
        &self,
        path: PathBuf,
        modified: Option<i64>,
    ) -> Option<(usize, Arc<AtomicU64>)> {
        if !self.track_subtrees {
            return None;
        }

        let mut subtrees = self.subtrees.lock().ok()?;
        if subtrees.len() >= MAX_SUBTREES {
            return None;
        }

        let index = subtrees.len();
        let bytes = Arc::new(AtomicU64::new(0));
        subtrees.push(TrackedSubtree {
            path,
            modified,
            bytes: bytes.clone(),
            skipped: AtomicBool::new(false),
        });

        Some((index, bytes))
    }

    pub(super) fn collect_subtrees(&self) -> Vec<(PathBuf, u64, Option<i64>)> {
        let Ok(mut subtrees) = self.subtrees.lock() else {
            return Vec::new();
        };

        subtrees
            .drain(..)
            .filter(|entry| !entry.skipped.load(Ordering::Relaxed))
            .map(|entry| {
                (
                    entry.path,
                    entry.bytes.load(Ordering::Relaxed),
                    entry.modified,
                )
            })
            .collect()
    }
}
