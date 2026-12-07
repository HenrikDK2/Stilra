//! Search the XDG application catalog and visible files on one worker.

use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    thread,
};

use stilra_os::xdg;
use stilra_sys::eventfd::EventFd;

use crate::{Applications, DesktopEntry};

mod files;
mod typo;

const BATCH_SIZE: usize = 512;

/// A cumulative snapshot. File matches keep their order as more arrive.
pub struct Matches {
    pub generation: u64,
    pub apps: Arc<[DesktopEntry]>,
    pub files: Vec<PathBuf>,
    pub scanning: bool,
}

/// An on-demand search with one worker, one latest request and one latest reply.
///
/// ```no_run
/// let search = stilra_desktop::search::Search::start(8)?;
/// let generation = search.query("notes");
/// // Wait for search.as_fd() to read ready before taking the snapshot.
/// assert!(generation > 0);
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Search {
    shared: Arc<Shared>,
    wake: EventFd,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    ready: Condvar,
}

#[derive(Default)]
struct State {
    generation: u64,
    query: Option<String>,
    reply: Option<Matches>,
    stopped: bool,
}

impl Search {
    /// Keep up to `limit` application and file matches each.
    pub fn start(limit: usize) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let wake = EventFd::new(0, false)?;
        let worker = shared.clone();
        let signal = wake.try_clone()?;

        thread::Builder::new()
            .name("desktop-search".into())
            .spawn(move || worker.run(&signal, limit))?;

        Ok(Self { shared, wake })
    }

    /// Replace the previous query, including with an empty query to cancel it.
    pub fn query(&self, query: &str) -> u64 {
        let mut state = self.shared.state.lock().unwrap();
        state.generation += 1;
        state.query = Some(query.trim().to_lowercase());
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

    fn run(&self, wake: &EventFd, limit: usize) {
        let applications = Applications::installed();
        let apps: Vec<_> = applications
            .visible()
            .into_iter()
            .filter(|app| app.exec.is_some())
            .map(|app| (app.name.to_lowercase(), app.id.to_lowercase(), app))
            .collect();
        let mut files = files::FileNames::new(xdg::home());

        while let Some((generation, query)) = self.next_query() {
            if query.is_empty() {
                continue;
            }

            let tokens: Vec<_> = query.split_whitespace().collect();
            let apps = app_matches(&apps, &query, &tokens, limit);
            let mut found = Vec::new();
            let mut possible = Vec::new();
            let mut cursor = 0;
            let mut published = 0;
            self.publish(wake, snapshot(generation, &apps, &found, true));

            while self.current(generation) {
                if cursor == files.len() {
                    files.advance(BATCH_SIZE);
                }

                let end = (cursor + BATCH_SIZE).min(files.len());
                files.matches(cursor..end, &tokens, (&mut found, &mut possible), limit);
                cursor = end;
                let more = found.len() < limit && (!files.complete() || cursor < files.len());

                if !more && found.len() < limit {
                    possible.truncate(limit - found.len());
                    found.append(&mut possible);
                }

                if !more || found.len() != published {
                    self.publish(wake, snapshot(generation, &apps, &found, more));
                    published = found.len();
                }

                if !more {
                    break;
                }
            }
        }
    }
}

fn app_matches(
    apps: &[(String, String, &DesktopEntry)],
    query: &str,
    tokens: &[&str],
    limit: usize,
) -> Arc<[DesktopEntry]> {
    let mut ranked: Vec<_> = apps
        .iter()
        .filter_map(|(name, id, app)| {
            let rank = if name == query {
                0
            } else if name.starts_with(query) {
                1
            } else if tokens.iter().all(|token| name.contains(token)) {
                2
            } else if tokens.iter().all(|token| id.contains(token)) {
                3
            } else if tokens
                .iter()
                .all(|token| name.contains(token) || typo::matches(name, token))
            {
                4
            } else if tokens
                .iter()
                .all(|token| id.contains(token) || typo::matches(id, token))
            {
                5
            } else {
                return None;
            };

            Some((rank, name, id, *app))
        })
        .collect();
    ranked.sort_unstable_by(|a, b| (&a.0, a.1, a.2).cmp(&(&b.0, b.1, b.2)));
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, _, app)| app.clone())
        .collect()
}

fn snapshot(
    generation: u64,
    apps: &Arc<[DesktopEntry]>,
    files: &[PathBuf],
    scanning: bool,
) -> Matches {
    Matches {
        generation,
        apps: apps.clone(),
        files: files.to_vec(),
        scanning,
    }
}
