//! Frame thumbnails for video files from installed decoders.
//!
//! Order: freedesktop shared cache (read-only), Stilra cache, then the installed
//! `*.thumbnailer` for the MIME type, `ffmpegthumbnailer` and `ffmpeg`. Nothing is
//! linked in; a missing decoder leaves the type icon.
//!
//! Size rule: `thumbnail-max` does not apply, since decoders seek instead of reading the
//! file. Zero-length files and files changed in the last two seconds are skipped, a decoder
//! gets ten seconds, and its PNG is decoded under `thumbnail-pixels` and 32 MiB.

use std::{
    collections::HashSet,
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, SystemTime},
};

use stilra_desktop_entries::MimeGlobs;
use stilra_image_thumbnail::thumbnail::{Key, Tile};
use stilra_os_api::xdg;
use stilra_sys::{fs::open_regular, time::monotonic_ns};
use stilra_sys_proc::process_output::run_timeout;

use files_core::Stamp;

use super::{
    Loader, Ready, Request, Result,
    decoder::{Decoder, Decoders},
    shared,
};

const TIMEOUT: Duration = Duration::from_secs(10);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OUTPUT: u64 = 32 * 1024 * 1024;
const SETTLE: Duration = Duration::from_secs(2);
const SEEK_FRACTION: f64 = 0.1;
/// Partitions the disk cache so a decoder change never serves older tiles.
const VARIANT: u64 = u64::from_le_bytes(*b"video2\0\0");

/// The `video/*` MIME type of a file name, from the installed MIME database.
pub fn video_mime(name: &OsStr) -> Option<&'static str> {
    static GLOBS: OnceLock<MimeGlobs> = OnceLock::new();

    GLOBS
        .get_or_init(MimeGlobs::installed)
        .lookup(name.to_str()?)
        .filter(|mime| mime.starts_with("video/"))
}

enum Extracted {
    Tile(Tile),
    Failed,
    /// Timed out or cancelled: trying another decoder would only repeat the wait.
    Stop,
}

/// One video lane worker. Decoders are discovered once; failures are logged once.
pub struct Worker {
    decoders: Option<Decoders>,
    scratch: Option<PathBuf>,
    logged: HashSet<String>,
    serial: u64,
    timeout: Duration,
}

impl Default for Worker {
    fn default() -> Self {
        Self::new(None, xdg::runtime_dir())
    }
}

impl Worker {
    fn new(decoders: Option<Decoders>, scratch: Option<PathBuf>) -> Self {
        Self {
            decoders,
            scratch,
            logged: HashSet::new(),
            serial: 0,
            timeout: TIMEOUT,
        }
    }

    pub fn load(&mut self, loader: &Mutex<Loader>, request: Request) -> Result {
        match request.path.file_name().and_then(video_mime) {
            Some(mime) => self.run(loader, request, mime),
            None => Result::Finished(None),
        }
    }

    fn run(&mut self, loader: &Mutex<Loader>, request: Request, mime: &str) -> Result {
        if request.cancelled() {
            return Result::Cancelled;
        }

        let start = monotonic_ns();

        if !loader
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .admit(&request)
        {
            return Result::Excluded;
        }

        let Ok(file) = open_regular(&request.path) else {
            return Result::Finished(None);
        };
        let Ok(metadata) = file.metadata() else {
            return Result::Finished(None);
        };
        if let Some(delay) = settling(&metadata) {
            return Result::Settling(monotonic_ns().saturating_add(delay.as_nanos() as u64));
        }
        let produced = self.produce(loader, &request, mime, file, metadata);

        if request.cancelled() {
            return Result::Cancelled;
        }

        Result::Finished(produced.map(|(tile, hit)| Ready {
            program: None,
            tile,
            hit,
            elapsed: monotonic_ns() - start,
        }))
    }

    fn produce(
        &mut self,
        loader: &Mutex<Loader>,
        request: &Request,
        mime: &str,
        file: fs::File,
        metadata: fs::Metadata,
    ) -> Option<(Tile, bool)> {
        let limits = request.limits;

        if metadata.len() == 0 {
            return None;
        }

        let (size, pixels) = (request.size, limits.pixels);
        let stamp = Stamp::from(&metadata);
        let unchanged = || {
            file.metadata().is_ok_and(|now| Stamp::from(&now) == stamp)
                && request
                    .path
                    .symlink_metadata()
                    .is_ok_and(|now| Stamp::from(&now) == stamp)
        };

        if let Some(tile) = shared::lookup(&request.path, metadata.mtime(), size, pixels) {
            return unchanged().then_some((tile, true));
        }

        let key = Key::new(&metadata, request.size).with_variant(VARIANT);

        if let Some(tile) = super::cached::read(loader, request, key) {
            return unchanged().then_some((tile, true));
        }

        let chain = self
            .decoders
            .get_or_insert_with(Decoders::installed)
            .chain(mime);

        if chain.is_empty() {
            self.log_once(
                "none",
                "files: no video thumbnailer installed (*.thumbnailer, ffmpegthumbnailer, ffmpeg)",
            );
            return None;
        }

        for decoder in chain {
            if request.cancelled() {
                return None;
            }

            match self.extract(&decoder, request, &file) {
                Extracted::Tile(tile) => {
                    if !unchanged() || request.cancelled() {
                        return None;
                    }

                    loader
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .remember(key, &tile, limits);
                    return Some((tile, false));
                }
                Extracted::Failed => {}
                Extracted::Stop => return None,
            }
        }

        None
    }

    fn extract(&mut self, decoder: &Decoder, request: &Request, source: &fs::File) -> Extracted {
        let name = decoder.name();
        let Some(output) = self.scratch_file() else {
            self.log_once("scratch", "files: no XDG_RUNTIME_DIR for video thumbnails");
            return Extracted::Stop;
        };

        let stop = || request.cancelled();
        let seek = decoder.probe(source).and_then(|command| {
            let (status, text) = run_timeout(command, PROBE_TIMEOUT, stop, 64).ok()?;
            let seconds: f64 = std::str::from_utf8(&text).ok()?.trim().parse().ok()?;
            (status.success() && seconds.is_finite() && seconds > 0.0)
                .then_some(seconds * SEEK_FRACTION)
        });
        let Ok(command) = decoder.command(source, output.path(), request.size, seek) else {
            return Extracted::Stop;
        };

        match run_timeout(command, self.timeout, stop, 0) {
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                self.log_once(
                    &format!("timeout {name}"),
                    &format!("files: {name} timed out"),
                );
                return Extracted::Stop;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                return Extracted::Stop;
            }
            Err(error) => {
                self.log_once(&format!("spawn {name}"), &format!("files: {name}: {error}"));
                return Extracted::Failed;
            }
            Ok((status, _)) if !status.success() => return Extracted::Failed,
            Ok(_) => {}
        }

        let Some(bytes) = output.read() else {
            return Extracted::Failed;
        };

        match Tile::decode(&bytes, request.size, request.limits.pixels) {
            Ok(tile) => Extracted::Tile(tile),
            Err(_) => {
                let message = format!("files: {name} wrote an unreadable image");
                self.log_once(&format!("output {name}"), &message);
                Extracted::Failed
            }
        }
    }

    fn scratch_file(&mut self) -> Option<Scratch> {
        let directory = self.scratch.as_ref()?;
        self.serial += 1;
        let name = format!("stilra-video-{}-{}.png", std::process::id(), self.serial);
        let path = directory.join(name);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .ok()?;

        Some(Scratch(path))
    }

    fn log_once(&mut self, key: &str, message: &str) {
        if self.logged.insert(key.to_owned()) {
            stilra_log::warn!("app", "{message}");
        }
    }
}

/// A private output file created by us, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn path(&self) -> &Path {
        &self.0
    }

    fn read(&self) -> Option<Vec<u8>> {
        let file = open_regular(&self.0).ok()?;
        let length = file.metadata().ok()?.len();

        if length == 0 || length > MAX_OUTPUT {
            return None;
        }

        let mut bytes = Vec::with_capacity(length as usize);
        file.take(MAX_OUTPUT + 1).read_to_end(&mut bytes).ok()?;

        (bytes.len() as u64 <= MAX_OUTPUT).then_some(bytes)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_file(&self.0)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            stilra_log::debug!(
                "files-thumb",
                error = err,
                "failed removing video thumbnail scratch"
            );
        }
    }
}

/// A file modified moments ago may still be downloading or recording.
fn settling(metadata: &fs::Metadata) -> Option<Duration> {
    metadata
        .modified()
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .filter(|age| *age < SETTLE)
        .map(|age| (SETTLE - age).max(Duration::from_millis(50)))
}

#[cfg(test)]
mod tests;
