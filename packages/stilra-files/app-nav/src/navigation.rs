pub mod folder_sizes;
pub mod metadata;
pub mod size_cache;

pub use files_navigation::{Direction, Navigation, Visit, visits};

use std::path::PathBuf;

use files_app_state::{App, Host};
use files_core::{Column, Entries};
use files_ops::{lanes::Priority, listing::Sizing, loader::Task};
use stilra_sys::{
    inotify::{DirectoryEvent, WatchId},
    time::monotonic_ns,
};

use self::metadata::MetadataImpl;

pub trait NavigationImpl {
    fn slow_listing_due(&mut self, now: u64) -> Option<u64>;
    fn navigate(&mut self, path: PathBuf, direction: Direction);
    fn relative_navigation(&mut self, direction: Direction);
    fn listed(
        &mut self,
        generation: u64,
        result: std::io::Result<Entries>,
        watch: Option<WatchId>,
        metadata_complete: bool,
    );
    fn release_directory_watches(&mut self);
    fn watch_change(&mut self, event: DirectoryEvent<'_>);
}

trait Local {
    fn slow_notice_due(&mut self, now: u64) -> Option<u64>;
    fn install_listing(
        &mut self,
        visit: Visit,
        entries: Entries,
        watch: Option<WatchId>,
        metadata_complete: bool,
    );
}

impl<D: Host> NavigationImpl for App<D> {
    /// Next wake for a pending listing: the slow-disk notice.
    fn slow_listing_due(&mut self, now: u64) -> Option<u64> {
        self.slow_notice_due(now)
    }

    fn navigate(&mut self, path: PathBuf, direction: Direction) {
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
        if let Err(error) = visits::accept_visit(queued, &path, || {
            self.cancel_marquee();
            self.dismiss_name();
            self.cancel_save_check();
            self.ops.created = None;
        }) {
            self.started = true;
            self.report(error.to_string());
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

    fn relative_navigation(&mut self, direction: Direction) {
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

    fn listed(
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
            Err(error) => {
                self.navigation.retired.extend(watch);
                if self.search.active() {
                    self.start_path_search(true);
                }

                self.report(error.to_string());
                self.pathbar.failed = self.pathbar.edit.is_some();
                self.started = true;
                self.invalidate();
            }
        }

        self.navigation.during_listing.clear();
        self.release_directory_watches();
    }

    fn release_directory_watches(&mut self) {
        self.navigation
            .release_unused(&self.watch, self.services.places_pending, |id| {
                self.sidebar.watched.iter().any(|entry| entry.id == id)
            });
    }

    fn watch_change(&mut self, event: DirectoryEvent<'_>) {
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

impl<D: Host> Local for App<D> {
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
}
