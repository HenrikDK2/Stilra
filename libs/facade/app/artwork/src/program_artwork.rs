//! Worker-only program artwork shared by file views and search.
//! No commands from a program or desktop entry are ever executed.
use std::{
    fs,
    io::Read,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};
use stilra_desktop_entries::{is_app_image, read_app_image_icon};
use stilra_image_thumbnail::thumbnail::{DiskCache, Key, Tile};
use stilra_os_api::xdg;
use stilra_os_files::mountinfo;
use stilra_sys::fs::open_regular;

mod native;
mod pe_icon;
pub(crate) use native::launcher;
pub use native::native_candidate;
pub use pe_icon::is_pe_name;

const APPIMAGE_VARIANT: u64 = u64::from_le_bytes(*b"appimg03");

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

/// Select how the caller has authorized reading a file.
pub enum Access<'a> {
    /// Search results. Only local programs, no persistent cache.
    Local,
    /// Explicit Properties request. Do not populate the listing cache.
    Explicit,
    /// A listing worker already checked the folder with `allowed`.
    /// Ordinary image thumbnails can use the same disk cache.
    Listing(Option<&'a mut DiskCache>),
}

/// Successful identification is independent of whether the file contains art.
pub struct Preview {
    pub program: bool,
    pub description: Option<&'static str>,
    pub tile: Option<Tile>,
    pub hit: bool,
}

/// Reuse desktop entry and icon theme lookups for the lifetime of a worker.
#[derive(Default)]
pub struct Lookup {
    native: native::Artwork,
}

impl Lookup {
    /// Finish a one-shot lookup and reuse its application scan for a picker.
    pub fn into_applications(self) -> stilra_desktop_entries::Applications {
        self.native
            .installed
            .unwrap_or_else(stilra_desktop_entries::Applications::installed)
    }

    /// Read bounded icon data from a regular file. Preserve the executable
    /// identity if artwork is missing, never infer an instruction to run it.
    pub fn lookup(
        &mut self,
        path: &Path,
        size: (usize, usize),
        limits: Limits,
        access: Access<'_>,
        cancelled: impl Fn() -> bool,
    ) -> Option<Preview> {
        if cancelled() || limits.bytes == 0 {
            return None;
        }
        let native = native_candidate(path);
        let program = native || is_pe_name(path) || is_app_image(path);
        if !program && !matches!(access, Access::Listing(_)) {
            return None;
        }
        if matches!(access, Access::Local) && !allowed(path.parent()?, Scope::Local) {
            return None;
        }
        if native {
            let item = self.native.program(
                path,
                size,
                limits,
                matches!(access, Access::Explicit),
                cancelled,
            )?;
            return Some(Preview {
                program: true,
                description: Some(item.description),
                tile: item.tile,
                hit: false,
            });
        }
        let disk = match access {
            Access::Listing(disk) => disk,
            _ => None,
        };
        let image = read(path, size, limits, disk, &cancelled);
        if cancelled() || (!program && image.is_none()) {
            return None;
        }
        let hit = image.as_ref().is_some_and(|(_, hit)| *hit);
        Some(Preview {
            program,
            description: None,
            tile: image.map(|(tile, _)| tile),
            hit,
        })
    }
}

fn icon(bytes: &[u8], size: (usize, usize), limits: Limits) -> Option<Tile> {
    let tile = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let png = stilra_image_encode::Png::checked_prefix(bytes)?;
        Tile::decode_icon_resource(png, size, limits.pixels)
            .or_else(|_| Tile::decode_icon(png, size, limits.pixels))
            .ok()?
    } else {
        Tile::decode_icon(bytes, size, limits.pixels).ok()?
    };
    tile.pixels
        .iter()
        .any(|pixel| *pixel >> 24 != 0)
        .then_some(tile)
}

fn read(
    path: &Path,
    size: (usize, usize),
    limits: Limits,
    disk: Option<&mut DiskCache>,
    cancelled: impl Fn() -> bool,
) -> Option<(Tile, bool)> {
    read_reporting(path, size, limits, disk, cancelled, |operation, error| {
        stilra_app_runtime::log("artwork", format_args!("cache {operation} failed: {error}"));
    })
}

fn read_reporting(
    path: &Path,
    size: (usize, usize),
    limits: Limits,
    disk: Option<&mut DiskCache>,
    cancelled: impl Fn() -> bool,
    mut report: impl FnMut(&'static str, std::io::Error),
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
        source_key
            .with_variant(APPIMAGE_VARIANT)
            .with_variant(limits.bytes)
            .with_variant(limits.pixels as u64)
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
        if let Err(error) = cache.trim(limits.disk) {
            report("trim", error);
            disk = None;
        } else if limits.disk != 0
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
        if app_image {
            icon(&bytes, size, limits)?
        } else {
            Tile::decode(&bytes, size, limits.pixels).ok()?
        }
    };

    if !cancelled() && Key::new(&file.metadata().ok()?, size) == source_key {
        if let Some(cache) = disk
            && let Err(error) = cache.insert(key, &tile, limits.disk)
        {
            report("insert", error);
        }

        Some((tile, false))
    } else {
        None
    }
}

pub fn allowed(directory: &Path, scope: Scope) -> bool {
    use mountinfo::Filesystem;
    let mounts: Vec<_> = match scope {
        Scope::None => return false,
        Scope::All => Vec::new(),
        Scope::Local => {
            let Ok(source) = fs::read("/proc/self/mountinfo") else {
                return false;
            };
            mountinfo::parse(&source).collect()
        }
    };
    // Preserve previews on block-backed FUSE volumes such as NTFS. Avoid
    // triggering a known automount while resolving a direct path.
    let candidate = |path| {
        scope == Scope::All
            || matches!(
                mountinfo::filesystem(&mounts, path),
                Some(Filesystem::Local | Filesystem::Other | Filesystem::FuseBlock)
            )
    };
    if directory.is_absolute() && !candidate(directory) {
        return false;
    }
    let Ok(real) = directory.canonicalize() else {
        return false;
    };

    candidate(&real)
        && !excluded(&[directory, real.as_path()])
        && (scope == Scope::All
            || fs::metadata(real).is_ok_and(|metadata| !mountinfo::removable(metadata.dev())))
}

/// Whether any of `directories` lies in the cache or trash, resolving those
/// roots once.
fn excluded(directories: &[&Path]) -> bool {
    let trash = xdg::data_home().map(|path| path.join("Trash"));
    let roots: Vec<(PathBuf, Option<PathBuf>)> = [xdg::cache_home(), trash]
        .into_iter()
        .flatten()
        .map(|root| {
            let real = root.canonicalize().ok();
            (root, real)
        })
        .collect();

    directories.iter().any(|directory| {
        roots.iter().any(|(root, real)| {
            directory.starts_with(root)
                || real
                    .as_ref()
                    .is_some_and(|path| directory.starts_with(path))
        }) || directory.components().any(|part| {
            let name = part.as_os_str().as_bytes();
            name == b".Trash" || name.starts_with(b".Trash-")
        })
    })
}

#[cfg(test)]
mod tests;
