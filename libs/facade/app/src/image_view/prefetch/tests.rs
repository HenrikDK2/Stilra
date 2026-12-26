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
        CACHE_BYTES,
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

    wait_for(&prefetch, 2, Duration::from_secs(3));

    // The worker's decode is reused once, failures included.
    assert!(taker.take(&next).unwrap().is_some());
    assert!(taker.take(&next).is_none(), "taken once");

    // Navigating elsewhere drops the cached neighbour and queues nothing.
    prefetch.want(vec![PathBuf::from("other")], Vec::new());
    assert!(taker.take(&previous).is_none(), "dropped");
    assert!(taker.take(Path::new("other")).is_none());
    assert_eq!(DECODES.load(Relaxed), 2);
}

fn wait_for(prefetch: &Prefetch, count: usize, timeout: Duration) {
    let (state, changed) = &*prefetch.shared;
    let (state, _) = changed
        .wait_timeout_while(state.lock().unwrap(), timeout, |s| s.cache.len() != count)
        .unwrap();
    assert_eq!(
        state.cache.len(),
        count,
        "cache publication timeout: wanted {:?}, busy {:?}",
        state.wanted,
        state.busy
    );
}

#[test]
#[should_panic(expected = "cache publication timeout")]
fn missing_publication_has_bounded_diagnostics() {
    let (prefetch, _) = Prefetch::new(decode).unwrap();
    wait_for(&prefetch, 1, Duration::ZERO);
}

#[test]
fn odd_levels_and_foreground_handoff_respect_budget() {
    let pixels = vec![0; 9];
    let levels = super::super::Pyramid::build(&pixels, (3, 3));
    assert_eq!(
        bytes(&Some(Picture {
            width: 3,
            height: 3,
            pixels,
            levels
        })),
        (9 + 4 + 1) * 4
    );
    let dir = Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
    let path = dir.path().join("a.ppm");
    fs::write(&path, RED).unwrap();

    let (prefetch, taker) = Prefetch::new(super::super::picture).unwrap();
    prefetch.want(vec![path.clone()], Vec::new());
    let calls = AtomicUsize::new(0);
    run(
        &prefetch.shared,
        vec![path.clone()],
        &mpsc::channel().1,
        3,
        |file| {
            calls.fetch_add(1, Relaxed);
            prefetch.want(vec![file.to_owned()], Vec::new());
            super::super::picture(file)
        },
    );
    assert!(prefetch.shared.0.lock().unwrap().cache.is_empty());
    assert!(taker.take(&path).unwrap().is_some());
    assert_eq!(calls.load(Relaxed), 1);
    assert!(taker.take(&path).is_none());
}
