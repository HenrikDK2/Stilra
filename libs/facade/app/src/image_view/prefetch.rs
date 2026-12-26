//! Decode-ahead of the images next to the shown one (switch `image-view-prefetch`).
//!
//! After the shown image arrives the loader names its neighbours, next first. A worker decodes
//! them one at a time into a small cache bounded in bytes; a newer list drops entries and
//! queued work that are no longer neighbours, so navigation cancels stale decode-ahead. The
//! decode worker takes a cached picture, or waits for one in flight, instead of decoding again.

use std::{
    collections::{HashMap, HashSet},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
};

use crate::ui::widgets::Picture;

/// Decoded bytes the cache may hold, reductions included.
const CACHE_BYTES: usize = 192 << 20;

#[derive(PartialEq)]
struct Stamp {
    dev: u64,
    ino: u64,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Stamp {
    fn read(path: &Path) -> Option<Self> {
        // Follow links like the loader. Any metadata error forces a foreground decode.
        let meta = std::fs::metadata(path).ok()?;
        meta.is_file().then(|| Self {
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.size(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            changed: (meta.ctime(), meta.ctime_nsec()),
        })
    }
}

#[derive(Default)]
struct State {
    /// Paths whose decodes may stay cached.
    wanted: HashSet<PathBuf>,
    /// Decoded neighbours; `None` for a file that failed to decode.
    cache: HashMap<PathBuf, (Stamp, Option<Picture>)>,
    /// The path the worker is decoding.
    busy: Option<PathBuf>,
    // Navigation promotes an in-flight neighbour to a foreground request.
    selected: Option<PathBuf>,
    foreground: Option<(Stamp, Option<Picture>)>,
}

/// Pixel and reduction bytes of a cached picture.
fn bytes(picture: &Option<Picture>) -> usize {
    picture.as_ref().map_or(0, |picture| {
        let (mut width, mut height) = (picture.width, picture.height);
        let mut pixels = picture.pixels.capacity();
        for _ in 0..picture.levels.levels() {
            width = width.div_ceil(2);
            height = height.div_ceil(2);
            pixels = pixels.saturating_add(width.saturating_mul(height));
        }
        pixels.saturating_mul(size_of::<u32>())
    })
}

pub(super) struct Prefetch {
    shared: Arc<(Mutex<State>, Condvar)>,
    requests: mpsc::Sender<Vec<PathBuf>>,
}

impl Prefetch {
    /// Starts the worker; `decode` is the loader's decode.
    pub(super) fn new(decode: fn(&Path) -> Option<Picture>) -> std::io::Result<(Prefetch, Taker)> {
        let shared = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let (requests, incoming) = mpsc::channel::<Vec<PathBuf>>();
        let worker = Arc::downgrade(&shared);
        thread::Builder::new()
            .name("image-view-prefetch".into())
            .spawn(move || {
                while let Ok(mut wanted) = incoming.recv() {
                    wanted = incoming.try_iter().last().unwrap_or(wanted);
                    let Some(shared) = worker.upgrade() else {
                        break;
                    };

                    run(&shared, wanted, &incoming, CACHE_BYTES, decode);
                }
            })?;
        let taker = Taker(Arc::downgrade(&shared));

        Ok((Prefetch { shared, requests }, taker))
    }

    /// Keeps only cached pictures of `keep` and decodes `decode` ahead (a subset of `keep`).
    pub(super) fn want(&self, keep: Vec<PathBuf>, decode: Vec<PathBuf>) {
        let (state, changed) = &*self.shared;
        let evicted = {
            let mut state = state.lock().unwrap();
            let selected = if decode.is_empty() && keep.len() == 1 {
                keep.first().cloned()
            } else {
                None
            };

            let abandoned = if state.selected != selected {
                state.foreground.take()
            } else {
                None
            };

            state.selected = selected;
            let keep: HashSet<PathBuf> = keep.into_iter().collect();
            let (retained, dropped) = std::mem::take(&mut state.cache)
                .into_iter()
                .partition(|(cached, _)| keep.contains(cached));
            state.cache = retained;
            state.wanted = keep;
            (dropped, abandoned)
        };
        changed.notify_all();
        // Freed outside the lock.
        drop::<(HashMap<_, _>, _)>(evicted);
        if self.requests.send(decode).is_err() {
            state.lock().unwrap().busy = None;
            changed.notify_all();
            crate::log("image prefetch", "worker disconnected");
        }
    }

    /// Whether the cache comes to hold `count` pictures.
    #[cfg(test)]
    pub(super) fn settles_at(&self, count: usize) -> bool {
        let (state, changed) = &*self.shared;
        let wait = std::time::Duration::from_secs(3);
        let state = state.lock().unwrap();
        let (state, _) = changed
            .wait_timeout_while(state, wait, |state| state.cache.len() != count)
            .unwrap();

        state.cache.len() == count
    }
}

/// Decodes `wanted` in order until done or a newer list arrives.
fn run(
    shared: &(Mutex<State>, Condvar),
    mut wanted: Vec<PathBuf>,
    incoming: &mpsc::Receiver<Vec<PathBuf>>,
    budget: usize,
    decode: impl Fn(&Path) -> Option<Picture>,
) {
    let (state, changed) = shared;
    let mut index = 0;

    loop {
        if let Some(newer) = incoming.try_iter().last() {
            (wanted, index) = (newer, 0);
        }

        let Some(path) = wanted.get(index).cloned() else {
            return;
        };
        index += 1;

        {
            let mut state = state.lock().unwrap();

            if !state.wanted.contains(&path) || state.cache.contains_key(&path) {
                continue;
            }

            state.busy = Some(path.clone());
        }

        let entry = Stamp::read(&path).and_then(|before| {
            let picture = decode(&path);
            (Stamp::read(&path)? == before).then_some((before, picture))
        });
        let mut state = state.lock().unwrap();
        state.busy = None;
        let used: usize = state
            .cache
            .values()
            .map(|(_, picture)| bytes(picture))
            .sum();

        if let Some((stamp, picture)) = entry
            && state.wanted.contains(&path)
        {
            if state.selected.as_ref() == Some(&path) {
                state.foreground = Some((stamp, picture));
            } else if bytes(&picture) <= budget.saturating_sub(used) {
                state.cache.insert(path, (stamp, picture));
            }
        }

        changed.notify_all();
    }
}

/// The decode worker's side: takes prefetched pictures.
pub(super) struct Taker(std::sync::Weak<(Mutex<State>, Condvar)>);

impl Taker {
    /// The prefetched decode of `path`, waiting while it is in flight; `None` when it was
    /// not prefetched.
    pub(super) fn take(&self, path: &Path) -> Option<Option<Picture>> {
        self.take_waiting(path, || {})
    }

    fn take_waiting(&self, path: &Path, on_wait: impl Fn()) -> Option<Option<Picture>> {
        let shared = self.0.upgrade()?;
        let (state, changed) = &*shared;
        let mut state = state.lock().unwrap();

        loop {
            let foreground = if state.selected.as_deref() == Some(path) {
                state.foreground.take()
            } else {
                None
            };

            if let Some((stamp, picture)) = foreground.or_else(|| state.cache.remove(path)) {
                drop(state);
                return (Stamp::read(path)? == stamp).then_some(picture);
            }

            if state.busy.as_deref() != Some(path) || !state.wanted.contains(path) {
                return None;
            }

            on_wait();
            state = changed.wait(state).unwrap();
        }
    }
}

#[cfg(test)]
mod tests;
