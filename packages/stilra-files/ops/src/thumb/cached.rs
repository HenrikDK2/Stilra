//! Keep one cache writer but release the loader lock during tile I/O.
use super::{Key, Loader, Request, Tile};
use std::sync::Mutex;
use stilra_image::thumbnail::{ReadTile, TileRead};

pub(super) fn read(shared: &Mutex<Loader>, request: &Request, key: Key) -> Option<Tile> {
    if request.limits.disk == 0 || request.cancelled() {
        return None;
    }
    // opt-switch: owner=files since=2026-12-20
    if !stilra_sys::opt!("files-thumb-read") {
        return shared
            .lock()
            .unwrap()
            .cached(key, request.size, request.limits);
    }
    stilra_sys::opt_active!("files-thumb-read");
    load(shared, request, key, |plan| plan.read().ok())
}

fn load(
    shared: &Mutex<Loader>,
    request: &Request,
    key: Key,
    fetch: impl FnOnce(TileRead) -> Option<ReadTile>,
) -> Option<Tile> {
    let limits = request.limits;
    let plan = {
        let mut loader = shared.lock().unwrap();
        if request.cancelled() {
            return None;
        }
        let disk = loader.disk()?;
        if let Err(error) = disk.trim(limits.disk) {
            stilra_log::warn!("files", "cannot trim thumbnail cache: {error}");
            return None;
        }
        disk.plan(key, request.size)
    };
    let payload = fetch(plan)?;
    let mut loader = shared.lock().unwrap();
    if request.cancelled() {
        return None;
    }
    loader
        .disk()?
        .accept(payload)
        .filter(|tile| tile.source_pixels() <= limits.pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    };
    use stilra_image::thumbnail::DiskCache;
    use stilra_os::file_tree::Stage;

    #[test]
    fn cache_hit_releases_loader_and_obsolete_hit_is_discarded() {
        let stage = Stage::with_prefix(&std::env::temp_dir(), ".warm-tiles-").unwrap();
        let path = stage.path().join("tile.ppm");
        let bytes = b"P3 1 1 255 255 0 0\n";
        std::fs::write(&path, bytes).unwrap();
        let mut disk = DiskCache::open(stage.path().join("cache")).unwrap();
        let size = (240, 240);
        let key = Key::new(&path.metadata().unwrap(), size);
        let tile = Tile::decode(bytes, size, 1).unwrap();
        disk.insert(key, &tile, 1 << 20).unwrap();
        let loader = Mutex::new(Loader {
            disk: Some(Some(disk)),
            ..Default::default()
        });
        let request = Request {
            slot: 0,
            path,
            size,
            limits: super::super::Limits {
                disk: 1 << 20,
                ..Default::default()
            },
            policy_revision: 0,
            generation: 1,
            active_generation: Arc::new(AtomicU64::new(1)),
        };
        let barrier = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            let tasks: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        load(&loader, &request, key, |plan| {
                            barrier.wait();
                            plan.read().ok()
                        })
                    })
                })
                .collect();
            for task in tasks {
                assert_eq!(task.join().unwrap().unwrap().pixels, tile.pixels);
            }
        });
        assert!(
            load(&loader, &request, key, |plan| {
                assert!(loader.try_lock().is_ok());
                request.active_generation.store(2, Ordering::Relaxed);
                plan.read().ok()
            })
            .is_none()
        );
    }
}
