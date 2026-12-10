//! Background artwork for lists of desktop applications and documents.

use std::{
    io::{self, Read},
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
};

use stilra_desktop::MimeGlobs;
use stilra_icons::{IconLookup, Raster};
use stilra_image::thumbnail::Tile;
use stilra_sys::fs::open_regular;

use crate::{Completions, Lane};

/// Artwork identity, independent of the position of a result.
///
/// ```
/// use stilra_app::result_artwork::Source;
/// let source = Source::File("/home/sam/Photo.jpg".into());
/// ```
#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    App { id: String, icon: Option<String> },
    File(PathBuf),
}

/// Pixels ready for direct painting. Both variants use premultiplied ARGB.
///
/// ```text
/// let ((width, height), pixels) = artwork.pixels();
/// assert_eq!(width * height, pixels.len());
/// ```
pub enum Artwork {
    Icon(Raster),
    Preview(Tile),
}

impl Artwork {
    pub fn pixels(&self) -> ((usize, usize), &[u32]) {
        match self {
            Self::Icon(icon) => {
                let side = icon.side as usize;
                ((side, side), &icon.pixels)
            }
            Self::Preview(tile) => (tile.size, &tile.pixels),
        }
    }
}

type Reply = (Source, u32, Option<Artwork>);

/// Loads desktop icons and file thumbnails without blocking the UI.
///
/// ```no_run
/// use stilra_app::result_artwork::{Source, Worker};
/// let worker = Worker::start(36)?;
/// worker.request(Source::File("/home/sam/Photo.jpg".into()), 2);
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Worker {
    complete: Completions<Reply>,
    lane: Lane<(Source, u32)>,
}

impl Worker {
    pub fn start(size: u32) -> io::Result<Self> {
        let complete = Completions::new(1)?;
        let mut icons = None;
        let mut globs = None;
        let size = size.clamp(1, 128);

        let lane = complete.lane("result-artwork", 1, move |(source, scale)| {
            let artwork = match &source {
                Source::App { id, icon } => icons
                    .get_or_insert_with(|| IconLookup::new(stilra_desktop::icon_lookup()))
                    .app(id, icon.as_deref(), size, scale)
                    .map(Artwork::Icon),
                Source::File(path) => {
                    let globs = globs.get_or_insert_with(MimeGlobs::installed);
                    let mime = path
                        .file_name()
                        .and_then(|name| globs.lookup(name.to_str()?));
                    mime.and_then(|mime| {
                        if mime.starts_with("image/")
                            && let Some(tile) = preview(path, (size * scale) as usize)
                        {
                            return Some(Artwork::Preview(tile));
                        }

                        let icons = icons
                            .get_or_insert_with(|| IconLookup::new(stilra_desktop::icon_lookup()));
                        let (kind, _) = mime.split_once('/')?;
                        icons
                            .named(&mime.replace('/', "-"), size, scale)
                            .or_else(|| icons.named(&format!("{kind}-x-generic"), size, scale))
                            .map(Artwork::Icon)
                    })
                }
            };

            (source, scale, artwork)
        })?;

        Ok(Self { complete, lane })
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

fn preview(path: &Path, side: usize) -> Option<Tile> {
    const MAX_BYTES: u64 = 16 * 1024 * 1024;
    const MAX_PIXELS: usize = 24 * 1024 * 1024;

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
