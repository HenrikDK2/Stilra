//! Decode-ahead of the images next to the shown one (switch `image-view-prefetch`).
//!
//! After the shown image arrives the loader names its neighbours, next first. A worker decodes
//! them one at a time into a small cache bounded in bytes; a newer list drops entries and
//! queued work that are no longer neighbours, so navigation cancels stale decode-ahead. The
//! decode worker takes a cached picture, or waits for one in flight, instead of decoding again.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
};

use crate::ui::widgets::Picture;

/// Decoded bytes the cache may hold, reductions included.
const CACHE_BYTES: usize = 192 << 20;

#[derive(Default)]
struct State {
    /// Paths whose decodes may stay cached.
    wanted: HashSet<PathBuf>,
    /// Decoded neighbours; `None` for a file that failed to decode.
    cache: HashMap<PathBuf, Option<Picture>>,
    /// The path the worker is decoding.
    busy: Option<PathBuf>,
}

/// Pixel and reduction bytes of a cached picture.
fn bytes(picture: &Option<Picture>) -> usize {
    picture.as_ref().map_or(0, |p| p.pixels.len() * 4 * 4 / 3)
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
                    run(&shared, wanted, &incoming, decode);
                }
            })?;
        let taker = Taker(Arc::downgrade(&shared));

        Ok((Prefetch { shared, requests }, taker))
    }

    /// Keeps only cached pictures of `keep` and decodes `decode` ahead (a subset of `keep`).
    pub(super) fn want(&self, keep: Vec<PathBuf>, decode: Vec<PathBuf>) {
        let (state, _) = &*self.shared;
        let evicted = {
            let mut state = state.lock().unwrap();
            let keep: HashSet<PathBuf> = keep.into_iter().collect();
            let (retained, dropped) = std::mem::take(&mut state.cache)
                .into_iter()
                .partition(|(cached, _)| keep.contains(cached));
            state.cache = retained;
            state.wanted = keep;
            dropped
        };
        // Freed outside the lock.
        drop::<HashMap<_, _>>(evicted);
        let _ = self.requests.send(decode);
    }
}

/// Decodes `wanted` in order until done or a newer list arrives.
fn run(
    shared: &(Mutex<State>, Condvar),
    mut wanted: Vec<PathBuf>,
    incoming: &mpsc::Receiver<Vec<PathBuf>>,
    decode: fn(&Path) -> Option<Picture>,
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

        let picture = decode(&path);
        let mut state = state.lock().unwrap();
        state.busy = None;
        let used: usize = state.cache.values().map(bytes).sum();

        if state.wanted.contains(&path) && used + bytes(&picture) <= CACHE_BYTES {
            state.cache.insert(path, picture);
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
        let shared = self.0.upgrade()?;
        let (state, changed) = &*shared;
        let mut state = state.lock().unwrap();

        loop {
            if let Some(picture) = state.cache.remove(path) {
                return Some(picture);
            }

            if state.busy.as_deref() != Some(path) {
                return None;
            }

            state = changed.wait(state).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    static DECODES: AtomicUsize = AtomicUsize::new(0);

    fn decode(path: &Path) -> Option<Picture> {
        DECODES.fetch_add(1, Relaxed);
        (path != Path::new("broken")).then(|| Picture {
            width: 1,
            height: 1,
            pixels: vec![0xff00_0000],
            levels: Default::default(),
        })
    }

    #[test]
    fn decodes_neighbours_once_and_drops_them_on_navigation() {
        let (prefetch, taker) = Prefetch::new(decode).unwrap();
        let (next, previous) = (PathBuf::from("next"), PathBuf::from("broken"));
        prefetch.want(
            vec![next.clone(), previous.clone()],
            vec![next.clone(), previous.clone()],
        );

        let state = &prefetch.shared.0;
        while state.lock().unwrap().cache.len() < 2 {
            thread::yield_now();
        }

        // The worker's decode is reused once, failures included.
        assert!(taker.take(&next).unwrap().is_some());
        assert!(taker.take(&next).is_none(), "taken once");

        // Navigating elsewhere drops the cached neighbour and queues nothing.
        prefetch.want(vec![PathBuf::from("other")], Vec::new());
        assert!(taker.take(&previous).is_none(), "dropped");
        assert!(taker.take(Path::new("other")).is_none());
        assert_eq!(DECODES.load(Relaxed), 2);
    }
}
