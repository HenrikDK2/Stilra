//! Directory navigation state: history, pending visits, watch book, missed events,
//! metadata batching, and folder size cache.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod metadata;
pub mod missed;
pub mod size_cache;
pub mod visits;
pub mod watches;

use std::{
    collections::{BTreeSet, HashSet},
    ffi::OsString,
    path::PathBuf,
};

use files_core::{EntryId, History, folder_sizes::FolderSizes};
use stilra_sys::inotify::WatchId;

pub const BATCH: usize = 512;
/// Back and forward entries kept per window.
pub const HISTORY_LIMIT: usize = 256;

#[derive(Clone, Copy)]
pub enum Direction {
    Visit,
    Back,
    Forward,
    Reload,
}

pub struct Navigation {
    pub history: History,
    pub installed_generation: Option<u64>,
    pub pending: Option<Visit>,
    pub generation: u64,
    pub watch: Option<WatchId>,
    pub changed: BTreeSet<OsString>,
    pub rescan: bool,
    pub metadata: Option<usize>,
    pub inflight_metadata: bool,
    pub folder_sizes: FolderSizes,
    pub size_cache: size_cache::SizeCache,
    /// The shown order came from a size-sorted listing. Late sizes never move rows until the
    /// next sort, visit or reload.
    pub size_settled: bool,
    pub metadata_start: u64,
    /// Dirty names stay owned until their reply, including across an interrupted visit.
    pub inflight_changes: BTreeSet<OsString>,
    /// Visible rows already queued for priority metadata during a huge-folder scan.
    pub visible_metadata_sent: HashSet<EntryId>,
    pub retired: HashSet<WatchId>,
    pub during_listing: missed::Missed,
}

pub struct Visit {
    pub path: PathBuf,
    pub direction: Direction,
    pub start: u64,
    /// The listing was requested sorted by size.
    pub sized: bool,
    /// Refresh work to restore if this visit fails before replacing the shown listing.
    pub rescan_before_visit: bool,
}

impl Navigation {
    pub fn new(path: PathBuf) -> Self {
        Self {
            history: History::new(path),
            installed_generation: None,
            pending: None,
            generation: 1,
            watch: None,
            changed: BTreeSet::new(),
            rescan: false,
            metadata: None,
            inflight_metadata: false,
            folder_sizes: FolderSizes::default(),
            size_cache: size_cache::SizeCache::default(),
            size_settled: false,
            metadata_start: 0,
            inflight_changes: BTreeSet::new(),
            visible_metadata_sent: HashSet::new(),
            retired: HashSet::new(),
            during_listing: missed::Missed::default(),
        }
    }

    pub fn with_disk_cache(path: PathBuf) -> Self {
        let mut navigation = Self::new(path);
        navigation.size_cache.attach_disk();
        navigation
    }

    pub fn begin(&mut self, generation: u64, mut visit: Visit) {
        self.interrupt_metadata();
        visit.rescan_before_visit = self.rescan
            || self
                .pending
                .as_ref()
                .is_some_and(|visit| visit.rescan_before_visit);
        self.rescan = false;
        self.generation = generation;
        self.folder_sizes.invalidate(None);
        self.pending = Some(visit);
    }

    pub fn failed(&mut self, visit: &Visit) {
        // Report a failed reload instead of immediately retrying it.
        if !matches!(visit.direction, Direction::Reload) {
            self.rescan |= visit.rescan_before_visit;
        }
    }

    pub fn show(&mut self, pending: Visit) {
        self.installed_generation = Some(self.generation);
        if pending.path != self.history.path() {
            self.changed.clear();
        }

        match pending.direction {
            Direction::Visit => {
                self.history.visit(pending.path);
                self.history.trim(HISTORY_LIMIT);
            }
            Direction::Back => self.history.go_back(),
            Direction::Forward => self.history.go_forward(),
            Direction::Reload => {}
        }
    }
}
