//! Wallpaper for a sign-in account: the frame its session published, else its configuration.

mod config;

pub use config::Configured;

use std::{borrow::Cow, path::Path};

use stilra_image::{Image, Mode, PackedPixels, published, render};

/// Readable wallpaper of one account.
///
/// ```no_run
/// use std::path::Path;
/// use stilra_lock_screen::wallpaper::Wallpaper;
/// let wallpaper = Wallpaper::load(Some(Path::new("/home/alice")));
/// ```
pub struct Wallpaper {
    kind: Kind,
}

enum Kind {
    /// Frames the account's session last showed, by output name, already placed and composed.
    Published(Vec<(String, Still)>),
    /// A configured picture, placed with the configured mode over the color.
    Picture(Still, Mode, u32),
    Solid(u32),
}

/// A decoded raster that can be packed once the outputs have built their backdrops.
struct Still {
    image: Image,
    packed: Option<PackedPixels>,
    opaque: bool,
}

impl Still {
    fn new(image: Image) -> Self {
        let opaque = image.pixels.iter().all(|pixel| pixel >> 24 == 255);

        Self {
            image,
            packed: None,
            opaque,
        }
    }

    fn compact(&mut self) {
        if self.opaque && !self.image.pixels.is_empty() {
            self.packed = Some(PackedPixels::from_opaque(std::mem::take(
                &mut self.image.pixels,
            )));
        }
    }

    fn raster(&mut self) -> &Image {
        if let Some(packed) = self.packed.take() {
            self.image.pixels = packed.into_pixels();
        }

        &self.image
    }
}

impl Wallpaper {
    /// Resolve relative paths and `~/` against the account's home directory.
    pub fn load(home: Option<&Path>) -> Option<Self> {
        config::load(home, None)
    }

    /// Load for the greeter, which runs as another user before sign-in. A frame the account's
    /// session published wins. Otherwise only regular files owned by `uid` and inside its home
    /// are read, links are not followed out of it, and the source is limited to 16 megapixels.
    pub fn load_for_account(home: Option<&Path>, uid: u32) -> Option<Self> {
        published::directory()
            .and_then(|directory| Self::load_published(&directory, uid))
            .or_else(|| config::load_confined(home?, uid))
    }

    /// The frames published for `uid` in the greeter's store, if any.
    pub fn load_published(directory: &Path, uid: u32) -> Option<Self> {
        let frames: Vec<_> = published::read_account(directory, uid)
            .into_iter()
            .map(|(name, image)| (name, Still::new(image)))
            .collect();

        (!frames.is_empty()).then_some(Self {
            kind: Kind::Published(frames),
        })
    }

    fn picture(image: Image, mode: Mode, color: u32) -> Self {
        Self {
            kind: Kind::Picture(Still::new(image), mode, color),
        }
    }

    fn solid(color: u32) -> Self {
        Self {
            kind: Kind::Solid(color),
        }
    }

    /// Whether this is a frame the account's session published.
    pub fn is_published(&self) -> bool {
        matches!(self.kind, Kind::Published(_))
    }

    /// Compact the sources after the outputs have built their backdrops.
    pub fn compact(&mut self) {
        match &mut self.kind {
            Kind::Published(frames) => frames.iter_mut().for_each(|(_, still)| still.compact()),
            Kind::Picture(still, ..) => still.compact(),
            Kind::Solid(_) => {}
        }
    }

    /// The unblurred backdrop for one output of `size` physical pixels: the frame published under
    /// the first of `names` that has one (else one of the same size, else the first), or the configured picture placed
    /// as the desktop places it.
    pub fn backdrop(&mut self, names: &[String], size: (usize, usize)) -> Option<Cow<'_, Image>> {
        match &mut self.kind {
            Kind::Published(frames) => {
                // perf-ok: three names, at most eight frames
                let index = names
                    .iter()
                    .find_map(|wanted| frames.iter().position(|(name, _)| name == wanted))
                    .or_else(|| {
                        frames
                            .iter()
                            .position(|(_, still)| (still.image.width, still.image.height) == size)
                    })
                    .unwrap_or(0);

                Some(Cow::Borrowed(frames[index].1.raster()))
            }
            Kind::Picture(still, Mode::Fill, _) => Some(Cow::Borrowed(still.raster())),
            Kind::Picture(still, mode, color) => {
                let pixels = render(Some(still.raster()), size.0, size.1, *mode, *color).ok()?;

                Some(Cow::Owned(Image {
                    width: size.0,
                    height: size.1,
                    pixels,
                }))
            }
            Kind::Solid(color) => Some(Cow::Owned(Image {
                width: 1,
                height: 1,
                pixels: vec![*color | 0xff00_0000],
            })),
        }
    }
}

/// Follows links like the account itself would. A pipe or device is rejected without blocking.
pub(super) fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    config::read_file(stilra_sys::fs::open_regular_follow_links(path).ok()?, limit)
}
