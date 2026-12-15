mod details;
mod watch;

use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use stilra_os::{file_usage::Usage, filename::is_single_component, permissions};
use stilra_sys::{fs::Space, rename};

use crate::{apps::Choices, thumb};
pub use watch::{PropertyLease, PropertyWatch};

/// One dialog's asynchronously loaded metadata and editable state.
pub struct Properties {
    pub entries: Vec<Entry>,
    pub choices: Option<Choices>,
    pub mime_description: Option<String>,
    pub accounts: Accounts,
    pub details: Vec<String>,
    pub storage: Vec<Storage>,
    pub preview: Option<Artwork>,
    pub program: bool,
}

/// General-tab raster with either a fitted photo or the listing's program artwork.
/// ```text
/// let preview = files_ops::properties::Artwork::Photo(stilra_image::Image {
///     width: 1, height: 1, pixels: vec![0xff000000],
/// });
/// assert_eq!(preview.raster().0, (1, 1));
/// ```
pub enum Artwork {
    Photo(stilra_image::Image),
    Program(thumb::Tile),
}

impl Artwork {
    pub fn raster(&self) -> ((usize, usize), &[u32]) {
        match self {
            Self::Photo(image) => ((image.width, image.height), &image.pixels),
            Self::Program(tile) => (tile.size, &tile.pixels),
        }
    }
}

pub struct Entry {
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub directory: bool,
    pub regular: bool,
    pub created: Option<i64>,
    pub modified: i64,
    pub accessed: i64,
    pub link: Option<PathBuf>,
}

pub struct Accounts {
    pub users: Vec<(u32, String)>,
    pub groups: Vec<(u32, String)>,
    pub login_uids: std::ops::RangeInclusive<u32>,
    pub interactive_users: Vec<u32>,
}

pub struct Storage {
    pub filesystem: String,
    pub mount: PathBuf,
    pub device: PathBuf,
    pub drive: Option<String>,
    pub space: Option<Space>,
}

pub enum Edit {
    Rename(PathBuf, String),
    Default(String, Box<stilra_desktop::DesktopEntry>),
    Mode {
        paths: Vec<PathBuf>,
        mask: u32,
        mode: u32,
        recursive: bool,
    },
    Owner {
        paths: Vec<PathBuf>,
        uid: Option<u32>,
        gid: Option<u32>,
        recursive: bool,
    },
    /// Hashes the file; the flag kills the hashing process when set.
    Checksum(PathBuf, Checksum, Arc<AtomicBool>),
}

#[derive(Clone, Copy)]
pub enum Checksum {
    Sha256,
    Md5,
}

pub enum Edited {
    Renamed(PathBuf),
    Default,
    Permissions,
    Ownership,
    Checksum(String),
}

impl Edit {
    /// The flag that kills this edit's child process, if it has one.
    pub fn stop_flag(&self) -> Option<Arc<AtomicBool>> {
        match self {
            Self::Checksum(_, _, stop) => Some(stop.clone()),
            _ => None,
        }
    }

    pub fn run(self) -> io::Result<Edited> {
        match self {
            Self::Rename(source, name) => {
                if !is_single_component(name.as_ref()) {
                    return Err(io::Error::other("Enter a single file name"));
                }

                let destination = source.with_file_name(name);
                rename::exclusive(&source, &destination)?;
                Ok(Edited::Renamed(destination))
            }
            Self::Default(mime, app) => {
                stilra_desktop::MimeHandlers::set_default(&mime, &app)?;
                Ok(Edited::Default)
            }
            Self::Mode {
                paths,
                mask,
                mode,
                recursive,
            } => {
                permissions::apply(&paths, mask, mode, recursive)?;
                Ok(Edited::Permissions)
            }
            Self::Owner {
                paths,
                uid,
                gid,
                recursive,
            } => {
                permissions::change_owner(&paths, uid, gid, recursive)?;
                Ok(Edited::Ownership)
            }
            Self::Checksum(path, algorithm, stop) => {
                details::checksum(&path, algorithm, &stop).map(Edited::Checksum)
            }
        }
    }
}

impl Properties {
    pub fn read(paths: &[PathBuf], limits: thumb::Limits, stop: &AtomicBool) -> io::Result<Self> {
        let entries = paths
            .iter()
            .map(|path| Entry::read(path))
            .collect::<io::Result<Vec<_>>>()?;

        let regular = match (paths, entries.as_slice()) {
            ([path], [entry]) if entry.regular => Some(path.as_path()),
            _ => None,
        };

        let choices = regular.map(|path| Choices::load(path, None));
        let mut program = false;
        let mut mime_description = choices
            .as_ref()
            .and_then(|choices| stilra_desktop::MimeGlobs::description(&choices.mime));
        let (details, preview) = regular.zip(choices.as_ref()).map_or_else(
            || (Vec::new(), None),
            |(path, choices)| {
                if crate::launcher::is_launcher(path) && !stop.load(Ordering::Relaxed) {
                    let preview = crate::launcher::icon(&mut None, path, (144, 144), limits);
                    (Vec::new(), preview.map(Artwork::Program))
                } else if stilra_desktop::is_app_image(path) || thumb::is_pe_name(path) {
                    let preview =
                        thumb::program_icon(path, limits, || stop.load(Ordering::Relaxed));
                    (Vec::new(), preview.map(Artwork::Program))
                } else if thumb::native_candidate(path)
                    && let Some(found) = thumb::NativeArtwork::default().program(
                        path,
                        (144, 144),
                        limits,
                        true,
                        || stop.load(Ordering::Relaxed),
                    )
                {
                    program = true;
                    mime_description = Some(found.description.into());
                    (Vec::new(), found.tile.map(Artwork::Program))
                } else {
                    let (details, preview) = details::read(path, &choices.mime, stop);
                    (details, preview.map(Artwork::Photo))
                }
            },
        );
        let (users, interactive_users) = details::users();

        Ok(Self {
            entries,
            choices,
            mime_description,
            accounts: Accounts {
                users,
                groups: details::accounts("group"),
                login_uids: details::login_uids(),
                interactive_users,
            },
            details,
            preview,
            program,
            storage: details::storage(paths),
        })
    }

    pub fn scan(
        paths: &[PathBuf],
        stop: &AtomicBool,
        watch: Option<Arc<PropertyWatch>>,
        progress: impl FnMut(Usage),
    ) -> (Usage, Option<PropertyLease>) {
        let mut lease = watch.map(PropertyLease::new);
        let usage = Usage::scan(paths, stop, progress, |directory| {
            if let Some(lease) = &mut lease {
                lease.add(directory);
            }
        });

        (usage, lease)
    }
}

impl Entry {
    fn read(path: &Path) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;

        Ok(Self {
            mode: metadata.mode(),
            uid: metadata.uid(),
            gid: metadata.gid(),
            directory: metadata.is_dir(),
            regular: metadata.is_file(),
            created: metadata.created().ok().and_then(|time| {
                time.duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|age| age.as_secs() as i64)
            }),
            modified: metadata.mtime(),
            accessed: metadata.atime(),
            link: metadata
                .is_symlink()
                .then(|| fs::read_link(path).ok())
                .flatten(),
        })
    }
}
