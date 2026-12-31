use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use stilra_app_artwork::program_artwork::{Access, Lookup, allowed};
pub use stilra_app_artwork::program_artwork::{Limits, Scope, is_pe_name, native_candidate};
pub use stilra_image_decode::{FORMATS, supported_path};
use stilra_image_thumbnail::thumbnail::{DiskCache, Key};
pub use stilra_image_thumbnail::thumbnail::{Tile, TileCache};
use stilra_os_api::xdg;
use stilra_sys::time::monotonic_ns;

mod cached;
mod decoder;
mod md5;
mod parallel;
mod shared;
mod video;

pub use parallel::Decoder;
pub use parallel::decode_all;
pub use video::Worker as VideoWorker;
pub use video::video_mime;

pub struct Request {
    /// Which parallel decoder lane the app sent it to, echoed in the reply. Zero otherwise.
    pub slot: usize,
    pub path: PathBuf,
    pub size: (usize, usize),
    pub limits: Limits,
    pub policy_revision: u64,
    pub generation: u64,
    pub active_generation: Arc<AtomicU64>,
}

impl Request {
    pub(crate) fn cancelled(&self) -> bool {
        self.generation != self.active_generation.load(Ordering::Relaxed)
    }
}

/// What a program's content says it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Program {
    AppImage,
    Other,
}

pub enum Result {
    Cancelled,
    Excluded,
    /// Recognized executable without usable application artwork.
    Program(Program),
    /// Retry after this monotonic deadline if the video is still wanted.
    Settling(u64),
    Finished(Option<Ready>),
}

pub struct Ready {
    /// Set when the artwork belongs to a program identified by its content.
    pub program: Option<Program>,
    pub tile: Tile,
    pub hit: bool,
    pub elapsed: u64,
}

struct Policy {
    directory: PathBuf,
    scope: Scope,
    revision: u64,
    allowed: bool,
}

/// Per-thread memory of which folder the last request passed the scope rules for.
#[derive(Default)]
pub(crate) struct Admission {
    policy: Option<Policy>,
}

impl Admission {
    /// Whether the request's folder may be thumbnailed under its scope rules.
    pub(crate) fn admit(&mut self, request: &Request) -> bool {
        let directory = request.path.parent().unwrap_or(Path::new("/"));

        if !self.policy.as_ref().is_some_and(|policy| {
            policy.directory == directory
                && policy.scope == request.limits.scope
                && policy.revision == request.policy_revision
        }) {
            self.policy = Some(Policy {
                directory: directory.to_owned(),
                scope: request.limits.scope,
                revision: request.policy_revision,
                allowed: allowed(directory, request.limits.scope),
            });
        }

        self.policy.as_ref().is_some_and(|policy| policy.allowed)
    }
}

/// Shared by the loader lanes. Holds the disk cache, which has one writer.
#[derive(Default)]
pub struct Loader {
    admission: Admission,
    icons: Option<stilra_icons_themes::IconLookup>,
    artwork: Lookup,
    disk: Option<Option<DiskCache>>,
    failure: Option<std::io::Error>,
}

impl Loader {
    pub fn load(&mut self, request: Request) -> Result {
        if request.cancelled() {
            return Result::Cancelled;
        }

        let start = monotonic_ns();

        if !self.admit(&request) {
            return Result::Excluded;
        }

        // A theme or icon can change independently of its launcher. Cache
        // only in the listing, never under the desktop file's disk key.
        let mut program = None;
        let tile = if crate::launcher::is_launcher(&request.path) {
            crate::launcher::icon(&mut self.icons, &request.path, request.size, request.limits)
                .map(|tile| (tile, false))
        } else {
            let cache = if native_candidate(&request.path) || request.limits.disk == 0 {
                None
            } else {
                Self::open_cache(&mut self.disk, &mut self.failure, xdg::cache_home)
            };
            self.artwork
                .lookup(
                    &request.path,
                    request.size,
                    request.limits,
                    Access::Listing(cache),
                    || request.cancelled(),
                )
                .and_then(|found| {
                    program = found.program.then(|| {
                        if found.description == Some("AppImage") {
                            Program::AppImage
                        } else {
                            Program::Other
                        }
                    });
                    found.tile.map(|tile| (tile, found.hit))
                })
        }
        .map(|(tile, hit)| Ready {
            program,
            tile,
            hit,
            elapsed: monotonic_ns() - start,
        });

        if request.cancelled() {
            Result::Cancelled
        } else if let (Some(program), true) = (program, tile.is_none()) {
            Result::Program(program)
        } else {
            Result::Finished(tile)
        }
    }

    /// Whether the request's folder may be thumbnailed under its scope rules.
    pub(crate) fn admit(&mut self, request: &Request) -> bool {
        self.admission.admit(request)
    }

    pub(super) fn disk(&mut self) -> Option<&mut DiskCache> {
        Self::open_cache(&mut self.disk, &mut self.failure, xdg::cache_home)
    }

    fn open_cache<'a>(
        disk: &'a mut Option<Option<DiskCache>>,
        failure: &mut Option<std::io::Error>,
        cache_home: impl FnOnce() -> Option<std::path::PathBuf>,
    ) -> Option<&'a mut DiskCache> {
        disk.get_or_insert_with(|| {
            let root = cache_home().ok_or_else(|| std::io::Error::other("No cache directory"));
            match root.and_then(|path| DiskCache::open(path.join("wm/files/thumbs"))) {
                Ok(cache) => Some(cache),
                Err(error) => {
                    *failure = Some(error);
                    None
                }
            }
        })
        .as_mut()
    }

    pub(crate) fn cached(
        &mut self,
        key: Key,
        size: (usize, usize),
        limits: Limits,
    ) -> Option<Tile> {
        if limits.disk == 0 {
            return None;
        }

        let cache = self.trimmed(limits.disk)?;

        cache
            .get(key, size)
            .filter(|tile| tile.source_pixels() <= limits.pixels)
    }

    pub(crate) fn remember(&mut self, key: Key, tile: &Tile, limits: Limits) {
        if limits.disk != 0
            && let Some(cache) = self.disk()
            && let Err(error) = cache.insert(key, tile, limits.disk)
        {
            self.failure = Some(error);
        }
    }

    fn trimmed(&mut self, limit: u64) -> Option<&mut DiskCache> {
        if let Err(error) = self.disk()?.trim(limit) {
            self.failure = Some(error);
            return None;
        }
        self.disk()
    }

    pub fn flush(&mut self) -> std::io::Result<()> {
        if let Some(Some(disk)) = &mut self.disk {
            if let Err(error) = disk.flush() {
                if let Some(previous) = self.failure.take() {
                    return Err(std::io::Error::other(format!(
                        "{previous}. Could not flush index: {error}"
                    )));
                }

                return Err(error);
            }
        } else {
            // Retry unavailable storage on the next batch.
            self.disk = None;
        }
        self.failure.take().map_or(Ok(()), Err)
    }
}
