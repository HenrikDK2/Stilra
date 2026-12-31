//! Image tiles decoded on several threads. Each thread owns its scope policy, icon lookup and
//! decoder state. Only the disk cache, which has one writer, is reached through the shared
//! loader's mutex, held for one lookup or insert and never across a decode.

use std::{io::Read, sync::Mutex};

use stilra_app_artwork::program_artwork::{is_pe_name, native_candidate};
use stilra_image_thumbnail::thumbnail::{Key, Tile};
use stilra_sys::{fs::open_regular, time::monotonic_ns};

use super::{Admission, Loader, Ready, Request, Result};

#[derive(Default)]
pub struct Decoder {
    admission: Admission,
    icons: Option<stilra_icons_themes::IconLookup>,
}

impl Decoder {
    pub fn load(&mut self, request: Request, shared: &Mutex<Loader>) -> Result {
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
        } else if native_candidate(path)
            || is_pe_name(path)
            || stilra_desktop_entries::is_app_image(path)
        {
            // Programs share cache keys and extraction state with the serial loader.
            return shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .load(request);
        } else {
            self.image(&request, shared)
        }
        .map(|(tile, hit)| Ready {
            program: None,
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

    fn image(&mut self, request: &Request, shared: &Mutex<Loader>) -> Option<(Tile, bool)> {
        let (size, limits) = (request.size, request.limits);
        let file = open_regular(&request.path).ok()?;
        let metadata = file.metadata().ok()?;

        if limits.bytes == 0 || metadata.len() > limits.bytes || request.cancelled() {
            return None;
        }

        let key = Key::new(&metadata, size);

        let current = || {
            !request.cancelled()
                && file
                    .metadata()
                    .is_ok_and(|info| Key::new(&info, size) == key)
                && request
                    .path
                    .symlink_metadata()
                    .is_ok_and(|info| Key::new(&info, size) == key)
        };
        if let Some(tile) = super::cached::read(shared, request, key) {
            return current().then_some((tile, true));
        }

        let tile = decode_opened(&file, size, limits, || request.cancelled())?;

        // A file changed during the decode must not be cached under its old identity.
        if current() {
            let mut loader = shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if request.cancelled() {
                return None;
            }
            loader.remember(key, &tile, limits);
            Some((tile, false))
        } else {
            None
        }
    }
}

/// Decodes an already-opened regular image file without re-opening its path.
fn decode_opened(
    file: &std::fs::File,
    size: (usize, usize),
    limits: super::Limits,
    cancelled: impl Fn() -> bool,
) -> Option<Tile> {
    let hint = file
        .metadata()
        .ok()
        .and_then(|meta| usize::try_from(meta.len().min(limits.bytes)).ok())
        .unwrap_or(0)
        .min(16 * 1024 * 1024);
    let mut bytes = Vec::with_capacity(hint);
    let mut source = file.take(limits.bytes.saturating_add(1));
    while !cancelled() {
        let previous = bytes.len();
        (&mut source).take(64 * 1024).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > limits.bytes {
            return None;
        }
        if bytes.len() - previous < 64 * 1024 {
            return Tile::decode_until(&bytes, size, limits.pixels, &cancelled).ok();
        }
    }
    None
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

    let workers = crate::thumbnail_workers();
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

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )]

    use super::*;
    use std::{
        fs,
        io::{Seek, SeekFrom},
    };

    #[test]
    fn obsolete_input_stops_at_the_next_chunk_boundary() {
        let stage =
            stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".tile-cancel-")
                .unwrap();
        let path = stage.path().join("large");
        fs::write(&path, vec![0; 512 * 1024]).unwrap();
        let mut input = open_regular(&path).unwrap();
        let calls = std::cell::Cell::new(0);
        assert!(
            decode_opened(&input, (4, 4), super::super::Limits::default(), || {
                calls.set(calls.get() + 1);
                calls.get() > 1
            })
            .is_none()
        );
        assert_eq!(input.stream_position().unwrap(), 64 * 1024);
    }

    #[test]
    fn decode_opened_enforces_limits_and_cancellation_without_reopening_path() {
        let dir = std::env::temp_dir().join(format!(
            "stilra-thumb-parallel-{}-{}",
            std::process::id(),
            stilra_os_api::random::hex(6).unwrap()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.ppm");
        fs::write(&path, b"P3 1 1 255 255 0 0\n").unwrap();

        let mut file = open_regular(&path).unwrap();
        // Replace the path on disk with a blue pixel after open; decode_opened must decode red from the fd.
        let replacement = dir.join("replacement.ppm");
        fs::write(&replacement, b"P3 1 1 255 0 0 255\n").unwrap();
        fs::rename(replacement, &path).unwrap();

        let normal = super::super::Limits::default();
        let tile = decode_opened(&file, (1, 1), normal, || false).expect("valid red PNM");
        // ARGB pixels distinguish the original red descriptor from the new blue path.
        assert_eq!(&*tile.pixels, &[0xffff_0000]);
        let blue = decode_opened(&open_regular(&path).unwrap(), (1, 1), normal, || false).unwrap();
        assert_eq!(&*blue.pixels, &[0xff00_00ff]);

        file.seek(SeekFrom::Start(0)).unwrap();
        let tight = super::super::Limits { bytes: 4, ..normal };
        assert!(decode_opened(&file, (1, 1), tight, || false).is_none());

        file.seek(SeekFrom::Start(0)).unwrap();
        assert!(decode_opened(&file, (1, 1), normal, || true).is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
