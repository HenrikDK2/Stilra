//! Search the XDG application catalog and visible files on one worker.

use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, atomic::AtomicBool},
    thread,
};

use stilra_sys::eventfd::EventFd;

use crate::DesktopEntry;

mod app_cache;
mod cache;
mod file_cache;
mod files;
mod rank;
mod steam;
mod typo;
mod usage;
mod warm;

use rank::{Query, Ranked};
use usage::Scores;
pub use usage::{Usage, remember};

const BATCH_SIZE: usize = 512;

/// A ranked snapshot, refreshed as better path matches arrive.
pub struct Matches {
    pub generation: u64,
    pub apps: Arc<[DesktopEntry]>,
    pub files: Vec<PathMatch>,
    pub scanning: bool,
}

/// A visible path as identified by the search worker.
///
/// ```text
/// use stilra_desktop_search::search::PathMatch;
/// let found = PathMatch { path: "/home/sam/Documents".into(), directory: true };
/// assert!(found.directory);
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct PathMatch {
    pub path: PathBuf,
    pub directory: bool,
}

/// An on-demand search with one worker, one latest request and one latest reply.
///
/// ```text
/// let search = stilra_desktop_search::search::Search::start(8)?;
/// let generation = search.query("notes");
/// // Wait for search.as_fd() to read ready before taking the snapshot.
/// assert!(generation > 0);
/// ```
pub struct Search {
    shared: Arc<Shared>,
    wake: EventFd,
}

#[derive(Default)]
struct Shared {
    /// `launcher-index-cache`, read on the thread that starts the search.
    persisted: bool,
    state: Mutex<State>,
    ready: Condvar,
}

#[derive(Default)]
struct State {
    generation: u64,
    query: Option<String>,
    /// The latest query, to run again when a persisted index is replaced by a fresher one.
    last: String,
    apps_update: Option<Vec<DesktopEntry>>,
    files_update: Option<files::FileNames>,
    reply: Option<Matches>,
    stopped: bool,
}

impl Search {
    /// Keep up to `limit` application and file matches each.
    pub fn start(limit: usize) -> io::Result<Self> {
        // opt-switch: owner=lead since=2026-12-17
        let persisted = stilra_sys::opt!("launcher-index-cache");
        let shared = Arc::new(Shared {
            persisted,
            ..Shared::default()
        });
        let wake = EventFd::new(0, false)?;
        let worker = shared.clone();
        let signal = wake.try_clone()?;

        thread::Builder::new()
            .name("desktop-search".into())
            .spawn(move || Shared::run(&worker, &signal, limit))?;

        Ok(Self { shared, wake })
    }

    /// Replace the previous query, including with an empty query to cancel it.
    pub fn query(&self, query: &str) -> u64 {
        let mut state = self.shared.state.lock().unwrap();
        state.generation += 1;
        state.last = query.trim().to_lowercase();
        state.query = Some(state.last.clone());
        state.reply = None;
        self.shared.ready.notify_one();

        state.generation
    }

    /// Drain readiness and take the latest available snapshot.
    pub fn take(&self) -> Option<Matches> {
        let _ = self.wake.read();
        self.shared.state.lock().unwrap().reply.take()
    }
}

impl AsFd for Search {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.wake.as_fd()
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().stopped = true;
        self.shared.ready.notify_one();
    }
}

impl Shared {
    fn next_query(&self) -> Option<(u64, String)> {
        let state = self.state.lock().unwrap();
        let mut state = self
            .ready
            .wait_while(state, |state| state.query.is_none() && !state.stopped)
            .unwrap();

        if state.stopped {
            return None;
        }

        Some((state.generation, state.query.take()?))
    }

    fn current(&self, generation: u64) -> bool {
        let state = self.state.lock().unwrap();
        !state.stopped && state.generation == generation
    }

    fn publish(&self, wake: &EventFd, reply: Matches) {
        let mut state = self.state.lock().unwrap();

        if !state.stopped && state.generation == reply.generation {
            state.reply = Some(reply);
            let _ = wake.signal(1);
        }
    }

    /// Install an index the checker found stale and run the latest query again on it.
    fn refresh(&self, apps: Option<Vec<DesktopEntry>>, files: Option<files::FileNames>) {
        let mut state = self.state.lock().unwrap();
        state.apps_update = apps.or(state.apps_update.take());
        state.files_update = files.or(state.files_update.take());

        if state.query.is_none() && !state.last.is_empty() {
            state.query = Some(state.last.clone());
        }

        self.ready.notify_one();
    }

    fn take_updates(&self) -> (Option<Vec<DesktopEntry>>, Option<files::FileNames>) {
        let mut state = self.state.lock().unwrap();

        (state.apps_update.take(), state.files_update.take())
    }

    fn run(self: &Arc<Self>, wake: &EventFd, limit: usize) {
        let mut apps = searchable(warm::applications(self));
        let mut files = None;
        let scores = Scores::load();

        while let Some((generation, query)) = self.next_query() {
            let (new_apps, new_files) = self.take_updates();
            apps = new_apps.map_or(apps, searchable);
            files = new_files.or(files);

            if query.is_empty() || limit == 0 {
                continue;
            }

            let query = Query::new(&query);
            let apps = app_matches(&apps, &query, &scores, limit);
            self.publish(wake, snapshot(generation, &apps, &[], true));

            if !self.current(generation) {
                continue;
            }

            let mut ranked = Ranked::new(limit, &scores);
            ranked.recent(&query);
            let files = files.get_or_insert_with(|| warm::files(self));
            let mut cursor = 0;
            let mut published = Vec::new();

            while self.current(generation) {
                if cursor == files.len() {
                    files.advance(BATCH_SIZE);
                }

                let end = (cursor + BATCH_SIZE).min(files.len());
                files.matches(cursor..end, &query, &mut ranked);
                cursor = end;
                let more = !files.complete() || cursor < files.len();

                if !more || ranked.paths().ne(published.iter()) {
                    published.clear();
                    published.extend(ranked.paths().cloned());
                    self.publish(wake, snapshot(generation, &apps, &published, more));
                    first_file_published(&published);
                }

                if !more {
                    files.save_once();
                    break;
                }
            }
        }
    }
}

/// Compares the persisted file index with the disk, for `benches/search.rs`.
#[doc(hidden)]
pub fn file_index_changed() -> bool {
    files::FileNames::stored()
        .and_then(|stored| files::FileNames::revalidate(files::FileNames::roots(), stored))
        .is_some()
}

fn first_file_published(files: &[PathMatch]) {
    static SEEN: AtomicBool = AtomicBool::new(false);

    if !files.is_empty() {
        stilra_trace::profile::phase_once("startup:first-file-result", &SEEN);
    }
}

type Searchable = Vec<(String, String, DesktopEntry)>;

fn searchable(entries: Vec<DesktopEntry>) -> Searchable {
    entries
        .into_iter()
        .map(|app| (app.name.to_lowercase(), app.id.to_lowercase(), app))
        .collect()
}

fn app_matches(
    apps: &[(String, String, DesktopEntry)],
    query: &Query<'_>,
    scores: &Scores,
    limit: usize,
) -> Arc<[DesktopEntry]> {
    if limit == 0 {
        return Arc::from([]);
    }
    let collect = || {
        apps.iter()
            .filter_map(|(name, id, app)| {
                let rank = query.app(name, id)?;
                let activity = std::cmp::Reverse(scores.get(Usage::App(&app.id)));
                Some(((rank, activity, name, id), app))
            })
            .collect::<Vec<_>>()
    };
    let mut ranked = collect();
    if limit >= ranked.len() / 2 {
        ranked.sort_unstable_by_key(|item| item.0);
    } else if ranked.is_sorted_by(|a, b| a.0 > b.0) {
        ranked.reverse();
    } else if !ranked.is_sorted_by_key(|item| item.0) {
        let (prefix, pivot, _) = ranked.select_nth_unstable_by_key(limit, |item| item.0);
        prefix.sort_unstable_by_key(|item| item.0);
        // Equal folded keys can represent different commands. Restore the full
        // sort's tie order if any of the published entries are affected.
        if prefix.windows(2).any(|pair| pair[0].0 == pair[1].0) || prefix[limit - 1].0 == pivot.0 {
            ranked = collect();
            ranked.sort_unstable_by_key(|item| item.0);
        }
    }
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, app)| app.clone())
        .collect()
}

fn snapshot(
    generation: u64,
    apps: &Arc<[DesktopEntry]>,
    files: &[PathMatch],
    scanning: bool,
) -> Matches {
    Matches {
        generation,
        apps: apps.clone(),
        files: files.to_vec(),
        scanning,
    }
}

#[test]
fn app_cutoff_keeps_the_full_sort_order_including_folded_ties() {
    for count in [0, 1, 8, 9, 17, 400, 4000] {
        for tied in [false, true] {
            let apps = searchable(
                (0..count)
                    .rev()
                    .map(|i| DesktopEntry {
                        id: if tied && i < 12 {
                            if i % 2 == 0 { "Aa".into() } else { "AA".into() }
                        } else {
                            format!("app{i}")
                        },
                        name: if tied && i < 12 {
                            "app".into()
                        } else {
                            format!("app{i}")
                        },
                        icon: Some(i.to_string()),
                        ..DesktopEntry::default()
                    })
                    .collect(),
            );
            let scores = Scores::default();
            let query = Query::new("app");
            let all = app_matches(&apps, &query, &scores, usize::MAX);
            for limit in [0, 1, 8, 9, 19] {
                assert_eq!(
                    &*app_matches(&apps, &query, &scores, limit),
                    &all[..count.min(limit)]
                );
            }
        }
    }
}
