mod folder_sizes;
mod metadata;
mod size_cache;

use std::{
    collections::{BTreeSet, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use files_core::{Column, Entries, History};
use files_ops::{lanes::Priority, listing::Sizing, loader::Task};
use stilra_sys::{
    inotify::{DirectoryEvent, WatchId},
    time::monotonic_ns,
};

use super::App;

const BATCH: usize = 512;
/// How long a size-sorted visit waits for folder sizes before showing the listing.
const SIZE_BOUND_NS: u64 = 2_000_000_000;

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Visit,
    Back,
    Forward,
    Reload,
}

pub(super) struct Navigation {
    pub history: History,
    pub pending: Option<Visit>,
    pub generation: u64,
    pub watch: Option<WatchId>,
    pub changed: BTreeSet<OsString>,
    pub rescan: bool,
    pub metadata: Option<usize>,
    pub inflight_metadata: bool,
    pub folder_sizes: folder_sizes::FolderSizes,
    pub size_cache: size_cache::SizeCache,
    /// Ends the folder measuring of the pending size-sorted listing.
    sizing: Option<Arc<AtomicBool>>,
    /// When the pending size-sorted listing stops waiting for folder sizes.
    sizing_due: Option<u64>,
    /// The shown order came from a size-sorted listing. Late sizes never move rows until the
    /// next sort, visit or reload.
    pub size_settled: bool,
    metadata_start: u64,
    retired: HashSet<WatchId>,
    during_listing: HashSet<WatchId>,
}

pub(super) struct Visit {
    pub path: PathBuf,
    pub direction: Direction,
    pub start: u64,
}

impl Navigation {
    pub fn new(path: PathBuf) -> Self {
        Self {
            history: History::new(path),
            pending: None,
            generation: 1,
            watch: None,
            changed: BTreeSet::new(),
            rescan: false,
            metadata: None,
            inflight_metadata: false,
            folder_sizes: folder_sizes::FolderSizes::default(),
            size_cache: size_cache::SizeCache::default(),
            sizing: None,
            sizing_due: None,
            size_settled: false,
            metadata_start: 0,
            retired: HashSet::new(),
            during_listing: HashSet::new(),
        }
    }

    pub fn show(&mut self, pending: Visit) {
        match pending.direction {
            Direction::Visit => self.history.visit(pending.path),
            Direction::Back => self.history.go_back(),
            Direction::Forward => self.history.go_forward(),
            Direction::Reload => {}
        }
    }
}

impl App {
    /// Next wake for a pending listing: the slow-disk notice or the end of folder measuring.
    pub fn slow_listing_due(&mut self, now: u64) -> Option<u64> {
        let sizing = self.size_bound_due(now);
        let notice = self.slow_notice_due(now);

        sizing.into_iter().chain(notice).min()
    }

    /// Stops measuring folders for the pending size-sorted listing once its bound passes.
    /// Folders not measured by then show blank sizes and keep their place in that visit.
    fn size_bound_due(&mut self, now: u64) -> Option<u64> {
        let due = self.navigation.sizing_due?;

        if now < due {
            return Some(due);
        }

        self.navigation.sizing_due = None;

        if let Some(stop) = &self.navigation.sizing {
            stop.store(true, Ordering::Relaxed);
        }

        None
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
        self.cancel_marquee();
        self.dismiss_name();
        let next = self.navigation.generation.wrapping_add(1).max(2);
        let device = self.mounts.device(&path);
        self.lanes.cancel(self.navigation.generation);
        let sized = self.settings.sort.column == Column::Size;
        let stop = Arc::new(AtomicBool::new(false));

        let task = if sized {
            Task::ListSized(
                path.clone(),
                Sizing {
                    known: self.navigation.size_cache.known(&path),
                    stop: stop.clone(),
                },
            )
        } else {
            Task::List(path.clone())
        };

        if self.lanes.load(next, device, Priority::Listing, task) {
            if !matches!(direction, Direction::Reload) {
                let current = self.navigation.history.path();
                self.navigation
                    .size_cache
                    .remember(current, &self.list.entries);
            }

            if let Some(old) = self.navigation.sizing.take() {
                old.store(true, Ordering::Relaxed);
            }

            self.navigation.sizing = sized.then_some(stop);
            self.navigation.sizing_due =
                sized.then(|| monotonic_ns() + SIZE_BOUND_NS / u64::from(stilra_os::time::scale()));
            self.navigation.generation = next;
            self.navigation.folder_sizes.invalidate(None);
            self.navigation.pending = Some(Visit {
                path,
                direction,
                start: monotonic_ns(),
            });
            self.navigation.changed.clear();
            self.navigation.rescan = false;
            self.navigation.metadata = None;
            self.navigation.inflight_metadata = false;

            if !self.status.is_empty() {
                self.status.clear();
                self.damage.add(self.layout.footer);
            }
        }
    }

    pub fn relative_navigation(&mut self, direction: Direction) {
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
    ) {
        if generation != self.navigation.generation {
            self.navigation.retired.extend(watch);
            self.release_directory_watches();
            return;
        }

        let Some(visit) = self.navigation.pending.take() else {
            return;
        };

        let sized = self.navigation.sizing.take().is_some();
        self.navigation.sizing_due = None;

        match result {
            Ok(entries) => {
                if sized {
                    self.navigation.size_cache.remember(&visit.path, &entries);
                }

                self.install_listing(visit, entries, watch);
                self.navigation.size_settled = sized;
            }
            Err(error) => {
                self.navigation.retired.extend(watch);
                self.report(format!("Could not open {}: {error}", visit.path.display()));
                self.pathbar.failed = self.pathbar.edit.is_some();
                self.started = true;
                self.invalidate();
            }
        }

        self.navigation.during_listing.clear();
        self.release_directory_watches();
    }

    fn release_directory_watches(&mut self) {
        if self.navigation.pending.is_none() {
            for watch in self.navigation.retired.drain() {
                if Some(watch) != self.navigation.watch
                    && !self.sidebar.watched.iter().any(|entry| entry.id == watch)
                {
                    let _ = self.watch.remove(watch);
                }
            }
        }
    }

    fn install_listing(&mut self, visit: Visit, mut entries: Entries, watch: Option<WatchId>) {
        if matches!(visit.direction, Direction::Reload) && visit.path == self.current() {
            entries.inherit_directory_sizes(&self.list.entries);
        }

        self.cancel_marquee();
        self.navigation.retired.extend(self.navigation.watch);
        self.navigation.watch = watch;
        self.navigation.rescan |=
            watch.is_some_and(|id| self.navigation.during_listing.contains(&id));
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
        self.list.reset(entries);
        self.reset_thumbnails();
        self.filter.clear();
        self.pathbar.edit = None;
        self.pathbar.failed = false;
        self.layout_pathbar();
        self.apply_filter();
        self.drop_layout_changed();
        self.pending_list_trace = Some(time);
        self.navigation.metadata = Some(0);
        self.navigation.metadata_start = time;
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

        if self.navigation.pending.is_some()
            && (event.name.is_some() || event.directory_changed())
            && self.navigation.during_listing.len() < 32
        {
            self.navigation.during_listing.extend(event.watch);
        }

        if event.watch != self.navigation.watch {
            return;
        }

        if event.directory_changed() {
            self.navigation.rescan = true;
        } else if let Some(name) = event.name {
            if self.navigation.changed.len() == BATCH {
                self.navigation.rescan = true;
            } else {
                self.navigation.changed.insert(name.to_owned());
            }
        }
    }
}
