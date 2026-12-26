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
        let (state, changed) = &*self.shared;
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
        changed.notify_all();
        // Freed outside the lock.
        drop::<HashMap<_, _>>(evicted);
        let _ = self.requests.send(decode);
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
            && used + bytes(&picture) <= CACHE_BYTES
        {
            state.cache.insert(path, (stamp, picture));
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
            if let Some((stamp, picture)) = state.cache.remove(path) {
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
mod tests {
    use super::*;
    use std::{
        env, fs,
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
        time::Duration,
    };
    use stilra_os_files::file_tree::Stage;

    const RED: &[u8] = b"P3 1 1 255 255 0 0\n";

    fn cached(path: &Path) -> (Prefetch, Taker) {
        let pair = Prefetch::new(super::super::picture).unwrap();
        pair.0.want(vec![path.to_owned()], vec![path.to_owned()]);
        let (state, changed) = &*pair.0.shared;
        let (state, _) = changed
            .wait_timeout_while(state.lock().unwrap(), Duration::from_secs(3), |s| {
                !s.cache.contains_key(path)
            })
            .unwrap();
        assert!(state.cache.contains_key(path));
        drop(state);
        pair
    }

    #[test]
    fn replacement_at_the_same_path_requires_fresh_pixels() {
        let dir = Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
        let path = dir.path().join("b.ppm");
        let replacement = dir.path().join("new.ppm");
        fs::write(&path, RED).unwrap();
        let (_prefetch, taker) = cached(&path);
        fs::write(&replacement, b"P3 1 1 255 0 0 255\n").unwrap();
        fs::rename(replacement, &path).unwrap();
        assert!(taker.take(&path).is_none());
    }

    #[test]
    fn closing_a_view_releases_neighbours_and_rejects_late_replies() {
        use super::super::{ImageLoader, motion_from_config};

        let dir = Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
        let path = dir.path().join("b.ppm");
        fs::write(&path, RED).unwrap();
        let mut loader = ImageLoader::with_motion(motion_from_config("")).unwrap();
        let (prefetch, taker) = cached(&path);
        loader.prefetch = prefetch;
        loader.mailbox.lock().unwrap().requested = Some(7);
        loader.cancel();
        assert!(taker.take(&path).is_none());
        assert!(loader.prefetch.shared.0.lock().unwrap().wanted.is_empty());
        assert!(!loader.mailbox.lock().unwrap().publish((7, None)));
    }

    #[test]
    fn cancelled_decode_does_not_wait_for_busy_neighbour() {
        let path = PathBuf::from("a");
        let (prefetch, taker) = Prefetch::new(super::super::picture).unwrap();
        prefetch.want(vec![path.clone()], Vec::new());
        prefetch.shared.0.lock().unwrap().busy = Some(path.clone());
        let (done, ready) = mpsc::channel();
        let (waiting, started) = mpsc::channel();
        thread::spawn(move || {
            let result = taker.take_waiting(&path, || waiting.send(()).unwrap());
            done.send(result.is_none()).unwrap();
        });
        started.recv_timeout(Duration::from_secs(3)).unwrap();
        prefetch.want(Vec::new(), Vec::new());
        assert!(ready.recv_timeout(Duration::from_secs(3)).unwrap());
    }

    #[test]
    fn deleted_neighbour_is_a_miss() {
        let dir = Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
        let path = dir.path().join("b.ppm");
        fs::write(&path, RED).unwrap();
        let (_prefetch, taker) = cached(&path);
        fs::remove_file(&path).unwrap();
        assert!(taker.take(&path).is_none());
    }

    #[test]
    fn repair_invalidates_cached_failure() {
        let dir = Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
        let path = dir.path().join("b.ppm");
        fs::write(&path, b"broken").unwrap();
        let (_prefetch, taker) = cached(&path);
        fs::write(&path, RED).unwrap();
        assert!(taker.take(&path).is_none());
    }

    #[test]
    fn file_changed_during_decode_is_never_cached() {
        let dir = Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
        let path = dir.path().join("b.ppm");
        fs::write(&path, RED).unwrap();
        let (prefetch, taker) = Prefetch::new(super::super::picture).unwrap();
        prefetch.want(vec![path.clone()], Vec::new());
        run(
            &prefetch.shared,
            vec![path.clone()],
            &mpsc::channel().1,
            |path| {
                let picture = super::super::picture(path);
                fs::write(path, b"broken").unwrap();
                picture
            },
        );
        assert!(prefetch.shared.0.lock().unwrap().cache.is_empty());
        assert!(taker.take(&path).is_none());
    }

    static DECODES: AtomicUsize = AtomicUsize::new(0);

    fn decode(path: &Path) -> Option<Picture> {
        DECODES.fetch_add(1, Relaxed);
        (!path.ends_with("broken")).then(|| Picture {
            width: 1,
            height: 1,
            pixels: vec![0xff00_0000],
            levels: Default::default(),
        })
    }

    #[test]
    fn decodes_neighbours_once_and_drops_them_on_navigation() {
        let (prefetch, taker) = Prefetch::new(decode).unwrap();
        let dir = Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
        let (next, previous) = (dir.path().join("next"), dir.path().join("broken"));
        fs::write(&next, RED).unwrap();
        fs::write(&previous, b"broken").unwrap();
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
