//! Image tiles decoded on several threads. Each thread owns its scope policy, icon lookup and
//! decoder state. Only the disk cache, which has one writer, is reached through the shared
//! loader's mutex, held for one lookup or insert and never across a decode.

use std::sync::Mutex;

use stilra_app::program_artwork::{Access, Lookup, is_pe_name, native_candidate};
use stilra_image::thumbnail::Key;
use stilra_sys::{fs::open_regular, time::monotonic_ns};

use super::{Admission, Loader, Ready, Request, Result};

#[derive(Default)]
pub(crate) struct Decoder {
    admission: Admission,
    icons: Option<stilra_icons::IconLookup>,
    artwork: Lookup,
}

impl Decoder {
    pub(crate) fn load(&mut self, request: Request, shared: &Mutex<Loader>) -> Result {
        if request.cancelled() {
            return Result::Cancelled;
        }

        let start = monotonic_ns();

        if !self.admission.admit(&request) {
            return Result::Excluded;
        }

        let path = &request.path;
        let (size, limits) = (request.size, request.limits);
        let tile = if crate::launcher::is_launcher(path) {
            crate::launcher::icon(&mut self.icons, path, size, limits).map(|tile| (tile, false))
        } else if native_candidate(path) || is_pe_name(path) || stilra_desktop::is_app_image(path) {
            // Programs share cache keys and extraction state with the serial loader.
            return shared.lock().unwrap().load(request);
        } else {
            self.image(&request, shared)
        }
        .map(|(tile, hit)| Ready {
            tile,
            hit,
            elapsed: monotonic_ns() - start,
        });

        if request.cancelled() {
            Result::Cancelled
        } else {
            Result::Finished(tile)
        }
    }

    fn image(
        &mut self,
        request: &Request,
        shared: &Mutex<Loader>,
    ) -> Option<(stilra_image::thumbnail::Tile, bool)> {
        let (size, limits) = (request.size, request.limits);
        let file = open_regular(&request.path).ok()?;
        let metadata = file.metadata().ok()?;

        if limits.bytes == 0 || metadata.len() > limits.bytes {
            return None;
        }

        let key = Key::new(&metadata, size);

        if let Some(tile) = shared.lock().unwrap().cached(key, size, limits) {
            return Some((tile, true));
        }

        let tile = self
            .artwork
            .lookup(&request.path, size, limits, Access::Listing(None), || {
                request.cancelled()
            })?
            .tile?;

        // A file changed during the decode must not be cached under its old identity.
        if !request.cancelled() && Key::new(&file.metadata().ok()?, size) == key {
            shared.lock().unwrap().remember(key, &tile, limits);
        }

        Some((tile, false))
    }
}

/// Decodes every path to a tile and returns how many produced one: sequentially under the
/// shared loader, or, with `files-thumb-parallel`, on as many decoders as the lanes use. For
/// benchmarks; the app submits through the lanes instead.
pub fn decode_all(
    paths: &[std::path::PathBuf],
    size: (usize, usize),
    limits: super::Limits,
) -> usize {
    use std::sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    };

    let request = |path: &std::path::PathBuf| Request {
        slot: 0,
        path: path.clone(),
        size,
        limits,
        policy_revision: 0,
        generation: 0,
        active_generation: Arc::new(AtomicU64::new(0)),
    };
    let shared = Mutex::new(Loader::default());
    let made = |result: Result| matches!(result, Result::Finished(Some(_)));

    // opt-switch: owner=lead since=2026-12-17
    if !stilra_sys::opt!("files-thumb-parallel") {
        let mut count = 0;
        for path in paths {
            count += usize::from(made(shared.lock().unwrap().load(request(path))));
        }
        return count;
    }

    let workers = crate::lanes::thumbnail_workers();
    let (next, count) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                let mut decoder = Decoder::default();
                while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                    count.fetch_add(
                        usize::from(made(decoder.load(request(path), &shared))),
                        Ordering::Relaxed,
                    );
                }
            });
        }
    });
    count.into_inner()
}
