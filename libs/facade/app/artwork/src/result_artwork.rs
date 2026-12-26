//! Background artwork for lists of desktop applications and documents.

mod changes;

use changes::Changes;
use std::{
    io::{self, Read},
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
    sync::Arc,
};

use stilra_desktop_entries::MimeGlobs;
use stilra_icons_themes::{IconLookup, Raster};
use stilra_image_thumbnail::thumbnail::Tile;
use stilra_sys::fs::open_regular;

use crate::{
    Completions, Lane,
    program_artwork::{Access, Limits, Lookup},
};

/// Artwork identity, independent of the position of a result.
///
/// ```
/// use stilra_app_artwork::result_artwork::Source;
/// let source = Source::File("/home/sam/Photo.jpg".into());
/// ```
#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    App { id: String, icon: Option<String> },
    File(PathBuf),
}

/// Premultiplied ARGB artwork or the standard executable fallback.
///
/// ```text
/// let ((width, height), pixels) = artwork.pixels()?;
/// assert_eq!(width * height, pixels.len());
/// ```
pub enum Artwork {
    Icon(Raster),
    Preview(Tile),
    Program(Option<Tile>),
}

impl Artwork {
    pub fn pixels(&self) -> Option<((usize, usize), &[u32])> {
        Some(match self {
            Self::Icon(icon) => {
                let side = icon.side as usize;
                ((side, side), &icon.pixels)
            }
            Self::Preview(tile) | Self::Program(Some(tile)) => (tile.size, &tile.pixels),
            Self::Program(None) => return None,
        })
    }
}

/// Bound source tracking and the popup artwork cache to the same working set.
pub const CACHE_CAPACITY: usize = 32;

type Reply = (Source, u32, Option<Artwork>);

/// Loads desktop icons and file thumbnails without blocking the UI.
///
/// ```no_run
/// use stilra_app_artwork::result_artwork::{Source, Worker};
/// let worker = Worker::start(36)?;
/// worker.request(Source::File("/home/sam/Photo.jpg".into()), 2);
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Worker {
    complete: Completions<Reply>,
    lane: Lane<(Source, u32)>,
    changes: Option<Arc<Changes>>,
}

impl Worker {
    pub fn start(size: u32) -> io::Result<Self> {
        let complete = Completions::new(1)?;
        let mut icons = None;
        let mut globs = None;
        let mut programs = Lookup::default();
        let size = size.clamp(1, 128);
        let changes = Changes::new().map(Arc::new);
        let observer = changes.clone();

        let lane = complete.lane("result-artwork", 1, move |(source, scale)| {
            let artwork = match &source {
                Source::App { id, icon } => icons
                    .get_or_insert_with(|| IconLookup::new(stilra_desktop_entries::icon_lookup()))
                    .app(id, icon.as_deref(), size, scale)
                    .map(Artwork::Icon),
                Source::File(path) => {
                    let physical = (size * scale) as usize;
                    if let Some(observer) = &observer {
                        observer.observe(path);
                    }
                    if let Some(item) = programs.lookup(
                        path,
                        (physical, physical),
                        Limits {
                            bytes: MAX_BYTES,
                            pixels: MAX_PIXELS,
                            disk: 0,
                            ..Limits::default()
                        },
                        Access::Local,
                        || false,
                    ) {
                        return (source, scale, Some(Artwork::Program(item.tile)));
                    }
                    let globs = globs.get_or_insert_with(MimeGlobs::installed);
                    let mime = path
                        .file_name()
                        .and_then(|name| globs.lookup(name.to_str()?));
                    mime.and_then(|mime| {
                        if mime.starts_with("image/")
                            && let Some(tile) = preview(path, physical)
                        {
                            return Some(Artwork::Preview(tile));
                        }

                        let icons = icons.get_or_insert_with(|| {
                            IconLookup::new(stilra_desktop_entries::icon_lookup())
                        });
                        MimeGlobs::icon_names(mime, None)
                            .into_iter()
                            .find_map(|name| icons.named(&name, size, scale))
                            .map(Artwork::Icon)
                    })
                }
            };

            (source, scale, artwork)
        })?;

        Ok(Self {
            complete,
            lane,
            changes,
        })
    }

    /// Wake on replacement of locally watched files without a polling timer.
    pub fn changes_fd(&self) -> Option<BorrowedFd<'_>> {
        self.changes.as_ref().map(|changes| changes.watch.as_fd())
    }

    pub fn drain_changes(&self, changed: impl FnMut(&Path)) {
        if let Some(changes) = &self.changes {
            changes.drain(changed);
        }
    }

    pub fn request(&self, source: Source, scale: u32) -> bool {
        self.lane.submit((source, scale.clamp(1, 4))).is_ok()
    }

    pub fn drain(&self, receive: impl FnMut(Reply)) -> io::Result<()> {
        self.complete.drain(receive)
    }
}

impl AsFd for Worker {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.complete.as_fd()
    }
}

const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PIXELS: usize = 24 * 1024 * 1024;

fn preview(path: &Path, side: usize) -> Option<Tile> {
    let file = open_regular(path).ok()?;
    let length = file.metadata().ok()?.len();

    if length > MAX_BYTES {
        return None;
    }

    let mut bytes = Vec::with_capacity(length as usize);
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;

    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }

    Tile::decode_fit(&bytes, (side, side), MAX_PIXELS).ok()
}
