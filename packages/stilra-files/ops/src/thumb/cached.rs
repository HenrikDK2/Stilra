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
        let (send, arrived) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let tasks: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        load(&loader, &request, key, |plan| {
                            let (release, start) = std::sync::mpsc::channel();
                            send.send(release).unwrap();
                            start
                                .recv_timeout(std::time::Duration::from_secs(5))
                                .unwrap();
                            plan.read().ok()
                        })
                    })
                })
                .collect();
            let waiting: [_; 4] = std::array::from_fn(|_| {
                arrived
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap()
            });
            for start in waiting {
                start.send(()).unwrap();
            }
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

    #[test]
    fn cold_warm_and_half_overlapping_png_windows_preserve_pixels() {
        use super::super::{Decoder, Limits, Result, Scope};
        use stilra_image::{Image, Png};
        let stage = Stage::with_prefix(&std::env::temp_dir(), ".png-windows-").unwrap();
        let disk = DiskCache::open(stage.path().join("cache")).unwrap();
        let loader = Mutex::new(Loader {
            disk: Some(Some(disk)),
            ..Default::default()
        });
        for index in 0..6 {
            let image = Image {
                width: 480,
                height: 300,
                pixels: vec![0xff00_0000 + index; 480 * 300],
            };
            std::fs::write(
                stage.path().join(format!("{index}.png")),
                Png::encode(&image).unwrap(),
            )
            .unwrap();
        }
        for (first, hits) in [(0, 0), (0, 4), (2, 2)] {
            let actual: usize = std::thread::scope(|scope| {
                let tasks: Vec<_> = (0..4)
                    .map(|slot| {
                        let index = first + slot;
                        let request = Request {
                            slot,
                            path: stage.path().join(format!("{index}.png")),
                            size: (240, 240),
                            limits: Limits {
                                scope: Scope::All,
                                ..Default::default()
                            },
                            policy_revision: 0,
                            generation: 1,
                            active_generation: Arc::new(AtomicU64::new(1)),
                        };
                        let shared = &loader;
                        scope.spawn(move || {
                            let Result::Finished(Some(ready)) =
                                Decoder::default().load(request, shared)
                            else {
                                panic!("missing tile")
                            };
                            assert!(
                                ready
                                    .tile
                                    .pixels
                                    .iter()
                                    .all(|&pixel| pixel == 0xff00_0000 + index as u32)
                            );
                            usize::from(ready.hit)
                        })
                    })
                    .collect();
                let mut total = 0;
                for task in tasks {
                    total += task.join().unwrap();
                }
                total
            });
            assert_eq!(actual, hits);
        }
    }
}
