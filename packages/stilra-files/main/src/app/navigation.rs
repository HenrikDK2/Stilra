mod folder_sizes;
mod metadata;
mod missed;
mod size_cache;
mod visits;
mod watches;

use std::{
    collections::{BTreeSet, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
};

use files_core::{Column, Entries, EntryId, History};
use files_ops::{lanes::Priority, listing::Sizing, loader::Task};
use stilra_sys::{
    inotify::{DirectoryEvent, WatchId},
    time::monotonic_ns,
};

use super::App;

const BATCH: usize = 512;
/// Back and forward entries kept per window.
const HISTORY_LIMIT: usize = 256;

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Visit,
    Back,
    Forward,
    Reload,
}

pub(super) struct Navigation {
    pub history: History,
    pub installed_generation: Option<u64>,
    pub pending: Option<Visit>,
    pub generation: u64,
    pub watch: Option<WatchId>,
    pub changed: BTreeSet<OsString>,
    pub rescan: bool,
    pub metadata: Option<usize>,
    pub inflight_metadata: bool,
    pub folder_sizes: folder_sizes::FolderSizes,
    pub size_cache: size_cache::SizeCache,
    /// The shown order came from a size-sorted listing. Late sizes never move rows until the
    /// next sort, visit or reload.
    pub size_settled: bool,
    metadata_start: u64,
    /// Dirty names stay owned until their reply, including across an interrupted visit.
    inflight_changes: BTreeSet<OsString>,
    /// Visible rows already queued for priority metadata during a huge-folder scan.
    visible_metadata_sent: HashSet<EntryId>,
    pub(super) retired: HashSet<WatchId>,
    during_listing: missed::Missed,
}

pub(super) struct Visit {
    pub path: PathBuf,
    pub direction: Direction,
    pub start: u64,
    /// The listing was requested sorted by size.
    pub sized: bool,
    /// Refresh work to restore if this visit fails before replacing the shown listing.
    rescan_before_visit: bool,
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
            folder_sizes: folder_sizes::FolderSizes::default(),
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

    fn begin(&mut self, generation: u64, mut visit: Visit) {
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

    fn failed(&mut self, visit: &Visit) {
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
                // opt-switch: owner=lead since=2026-12-17
                if stilra_sys::opt!("files-history-cap") {
                    stilra_sys::opt_active!("files-history-cap");
                    self.history.trim(HISTORY_LIMIT);
                }
            }
            Direction::Back => self.history.go_back(),
            Direction::Forward => self.history.go_forward(),
            Direction::Reload => {}
        }
    }
}

impl App {
    /// Next wake for a pending listing: the slow-disk notice.
    pub fn slow_listing_due(&mut self, now: u64) -> Option<u64> {
        self.slow_notice_due(now)
    }

    fn slow_notice_due(&mut self, now: u64) -> Option<u64> {
        let visit = self.navigation.pending.as_ref()?;
        let due = visit.start.saturating_add(300_000_000);

        if now < due {
            return Some(due);
        }

        if self.status.is_empty() {
            self.status = "Waiting for disk…".into();
            self.started = true;
            self.damage.add(self.layout.footer);
        }

        None
    }

    pub fn current(&self) -> &Path {
        self.navigation.history.path()
    }

    pub fn navigate(&mut self, path: PathBuf, direction: Direction) {
        let next = self.navigation.generation.wrapping_add(1).max(2);
        let device = self.mounts.device(&path);
        let sized = self.settings.sort.column == Column::Size;

        let sizing = Sizing {
            known: self.navigation.size_cache.known(&path),
        };
        let task = if sized {
            Task::ListSized(path.clone(), sizing, self.settings.sort)
        } else {
            Task::List(path.clone(), sizing, self.settings.sort)
        };

        let queued = self.lanes.load(next, device, Priority::Listing, task);
        if let Err(message) = visits::accept_visit(queued, &path, || {
            self.cancel_marquee();
            self.dismiss_name();
            self.cancel_save_check();
            self.ops.created = None;
        }) {
            self.started = true;
            self.report(message);
            return;
        }
        self.lanes.cancel(self.navigation.generation);
        self.cancel_path_search();
        self.queue_size_cache_load();
        if !matches!(direction, Direction::Reload) {
            let current = self.navigation.history.path();
            self.navigation
                .size_cache
                .remember(current, self.search.folder_entries(&self.list.entries));
        }

        self.queue_size_cache_save();

        self.navigation.begin(
            next,
            Visit {
                path,
                direction,
                start: monotonic_ns(),
                sized,
                rescan_before_visit: false,
            },
        );

        if !self.status.is_empty() {
            self.status.clear();
            self.damage.add(self.layout.footer);
        }
    }

    pub fn relative_navigation(&mut self, direction: Direction) {
        if matches!(direction, Direction::Reload) && self.search.active() {
            self.start_path_search(true);
            return;
        }
        let path = match direction {
            Direction::Back => self.navigation.history.back(),
            Direction::Forward => self.navigation.history.forward(),
            Direction::Reload => Some(self.current()),
            Direction::Visit => self.current().parent(),
        };

        if let Some(path) = path {
            self.navigate(path.to_owned(), direction);
        }
    }

    pub fn listed(
        &mut self,
        generation: u64,
        result: std::io::Result<Entries>,
        watch: Option<WatchId>,
        metadata_complete: bool,
    ) {
        match self.navigation.complete_listing(generation, result) {
            Ok(Some((visit, entries))) => {
                self.install_listing(visit, entries, watch, metadata_complete);
            }
            Ok(None) => {
                self.navigation.retired.extend(watch);
                self.release_directory_watches();
                return;
            }
            Err(message) => {
                self.navigation.retired.extend(watch);
                if self.search.active() {
                    self.start_path_search(true);
                }

                self.report(message);
                self.pathbar.failed = self.pathbar.edit.is_some();
                self.started = true;
                self.invalidate();
            }
        }

        self.navigation.during_listing.clear();
        self.release_directory_watches();
    }

    pub(super) fn release_directory_watches(&mut self) {
        self.navigation
            .release_unused(&self.watch, self.services.places_pending, |id| {
                self.sidebar.watched.iter().any(|entry| entry.id == id)
            });
    }

    fn install_listing(
        &mut self,
        visit: Visit,
        mut entries: Entries,
        watch: Option<WatchId>,
        metadata_complete: bool,
    ) {
        self.restore_folder_view();
        let reload = matches!(visit.direction, Direction::Reload) && visit.path == self.current();
        if reload {
            entries.inherit_directory_sizes(&self.list.entries);
        }

        self.cancel_marquee();
        self.navigation.retired.extend(self.navigation.watch);
        self.navigation.watch = watch;
        let time = visit.start;

        if self.picker.is_none() && !matches!(visit.direction, Direction::Reload) {
            self.lanes.load(
                0,
                None,
                Priority::Prefetch,
                Task::RememberFolder(visit.path.clone()),
            );
        }

        self.navigation.show(visit);
        self.navigation.catch_up();
        self.navigation.visible_metadata_sent.clear();
        self.dismiss_name();
        self.list.reset_for_visit(entries, reload);
        self.queue_file_types();
        self.reset_thumbnails();
        self.filter.clear();
        self.pathbar.edit = None;
        self.pathbar.failed = false;
        self.layout_pathbar();
        self.apply_filter();
        self.drop_layout_changed();
        self.pending_list_trace = Some(time);
        self.navigation.metadata_start = time;
        self.navigation.metadata = (!metadata_complete).then_some(0);

        if metadata_complete {
            self.metadata_complete();
        }

        self.status.clear();
        self.started = true;
        self.invalidate();
        self.queue_space();
    }

    pub fn watch_change(&mut self, event: DirectoryEvent<'_>) {
        if event.overflow() {
            self.navigation.rescan = true;
            self.queue_places();
            return;
        }

        if self.sidebar.watched.iter().any(|watch| watch.sees(&event)) {
            self.queue_places();
        }

        self.navigation
            .notice(event.watch, event.directory_changed(), event.name);
    }
}
