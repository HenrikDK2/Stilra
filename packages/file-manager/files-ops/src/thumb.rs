use std::{
    fs,
    io::Read,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use stilra_desktop::{is_app_image, read_app_image_icon};
use stilra_os::{mountinfo, xdg};
use stilra_sys::{fs::open_regular, time::monotonic_ns};

use stilra_image::thumbnail::{DiskCache, Key};
pub use stilra_image::thumbnail::{Tile, TileCache};

mod decoder;
mod md5;
mod native;
pub(crate) use native::Artwork as NativeArtwork;
pub use native::native_candidate;
mod pe_icon;
mod shared;
mod video;

pub use pe_icon::is_pe_name;
pub(crate) use video::Worker as VideoWorker;
pub use video::video_mime;

/// Partitions the disk cache for icons extracted from PE resources.
const PE_VARIANT: u64 = u64::from_le_bytes(*b"peicon\0\0");

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    None,
    Local,
    All,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub scope: Scope,
    pub bytes: u64,
    pub pixels: usize,
    pub disk: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            scope: Scope::Local,
            bytes: 64_000_000,
            pixels: 50_000_000,
            disk: 256_000_000,
        }
    }
}

pub struct Request {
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

pub enum Result {
    Cancelled,
    Excluded,
    /// Recognized executable without usable application artwork.
    Program,
    Finished(Option<Ready>),
}

pub struct Ready {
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

/// Shared by the loader lanes. The app submits one tile at a time.
#[derive(Default)]
pub(crate) struct Loader {
    policy: Option<Policy>,
    icons: Option<stilra_icons::IconLookup>,
    native: NativeArtwork,
    disk: Option<Option<DiskCache>>,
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
        let mut program = false;
        let tile = if crate::launcher::is_launcher(&request.path) {
            crate::launcher::icon(&mut self.icons, &request.path, request.size, request.limits)
                .map(|tile| (tile, false))
        } else if native_candidate(&request.path) {
            self.native
                .program(&request.path, request.size, request.limits, false, || {
                    request.cancelled()
                })
                .and_then(|found| {
                    program = true;
                    found.tile.map(|tile| (tile, false))
                })
        } else {
            read(
                &request.path,
                request.size,
                request.limits,
                self.disk(),
                || request.cancelled(),
            )
        }
        .map(|(tile, hit)| Ready {
            tile,
            hit,
            elapsed: monotonic_ns() - start,
        });

        if request.cancelled() {
            Result::Cancelled
        } else if program && tile.is_none() {
            Result::Program
        } else {
            Result::Finished(tile)
        }
    }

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

    fn disk(&mut self) -> Option<&mut DiskCache> {
        self.disk
            .get_or_insert_with(|| {
                xdg::cache_home()
                    .and_then(|path| DiskCache::open(path.join("wm/files/thumbs")).ok())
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

        let cache = self.disk()?;
        let _ = cache.trim(limits.disk);

        cache
            .get(key, size)
            .filter(|tile| tile.source_pixels() <= limits.pixels)
    }

    pub(crate) fn remember(&mut self, key: Key, tile: &Tile, limits: Limits) {
        if limits.disk != 0
            && let Some(cache) = self.disk()
        {
            let _ = cache.insert(key, tile, limits.disk);
        }
    }

    pub fn flush(&mut self) {
        if let Some(Some(disk)) = &mut self.disk {
            let _ = disk.flush();
        }
    }
}

/// Explicit item previews share the grid decoder and limits. They do not populate
/// the listing cache or apply its automatic prefetch scope.
pub(crate) fn program_icon(
    path: &Path,
    limits: Limits,
    cancelled: impl Fn() -> bool,
) -> Option<Tile> {
    read(path, (144, 144), limits, None, cancelled).map(|(tile, _)| tile)
}

fn read(
    path: &Path,
    size: (usize, usize),
    limits: Limits,
    disk: Option<&mut DiskCache>,
    cancelled: impl Fn() -> bool,
) -> Option<(Tile, bool)> {
    if cancelled() {
        return None;
    }

    let file = open_regular(path).ok()?;
    let metadata = file.metadata().ok()?;
    let app_image = is_app_image(path);
    let pe = pe_icon::is_pe_name(path);

    if limits.bytes == 0 || (!app_image && !pe && metadata.len() > limits.bytes) || cancelled() {
        return None;
    }

    let source_key = Key::new(&metadata, size);

    let key = if app_image {
        source_key.with_variant(limits.bytes)
    } else if pe {
        source_key
            .with_variant(PE_VARIANT)
            .with_variant(limits.bytes)
            .with_variant(limits.pixels as u64)
    } else {
        source_key
    };
    let mut disk = disk;

    if let Some(cache) = disk.as_mut() {
        let _ = cache.trim(limits.disk);

        if limits.disk != 0
            && let Some(tile) = cache.get(key, size)
        {
            return (tile.source_pixels() <= limits.pixels).then_some((tile, true));
        }
    }

    let tile = if pe {
        pe_icon::read_icon(&file, metadata.len(), size, limits, &cancelled)?
    } else {
        let bytes = if app_image {
            read_app_image_icon(&file, limits.bytes)?
        } else {
            let mut bytes = Vec::new();
            (&file)
                .take(limits.bytes.saturating_add(1))
                .read_to_end(&mut bytes)
                .ok()?;
            bytes
        };
        if bytes.len() as u64 > limits.bytes || cancelled() {
            return None;
        }
        Tile::decode(&bytes, size, limits.pixels).ok()?
    };

    if !cancelled() && Key::new(&file.metadata().ok()?, size) == source_key {
        if let Some(cache) = disk {
            let _ = cache.insert(key, &tile, limits.disk);
        }

        Some((tile, false))
    } else {
        None
    }
}

fn allowed(directory: &Path, scope: Scope) -> bool {
    let Ok(real) = directory.canonicalize() else {
        return false;
    };

    if [directory, real.as_path()].into_iter().any(excluded) {
        return false;
    }

    match scope {
        Scope::None => false,
        Scope::All => true,
        Scope::Local => {
            let Ok(source) = fs::read("/proc/self/mountinfo") else {
                return false;
            };

            let mount = mountinfo::parse(&source)
                .filter(|mount| real.starts_with(&mount.point))
                .max_by_key(|mount| mount.point.as_os_str().len());

            mount.is_some_and(|mount| {
                let filesystem = mount.filesystem.as_str();
                !filesystem.starts_with("fuse.")
                    && !matches!(
                        filesystem,
                        "nfs" | "nfs4" | "cifs" | "smb3" | "sshfs" | "smbfs"
                    )
                    && fs::metadata(real)
                        .is_ok_and(|metadata| !super::devices::removable(metadata.dev()))
            })
        }
    }
}

fn excluded(directory: &Path) -> bool {
    let trash = xdg::data_home().map(|path| path.join("Trash"));

    [xdg::cache_home(), trash]
        .into_iter()
        .flatten()
        .any(|root| {
            directory.starts_with(&root)
                || root
                    .canonicalize()
                    .is_ok_and(|path| directory.starts_with(path))
        })
        || directory.components().any(|part| {
            let name = part.as_os_str().as_bytes();
            name == b".Trash" || name.starts_with(b".Trash-")
        })
}
