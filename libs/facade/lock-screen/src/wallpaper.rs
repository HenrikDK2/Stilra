//! Wallpaper for a sign-in account: the frame its session published, else its configuration.

mod config;

pub use config::Configured;

use std::{borrow::Cow, path::Path};

use stilra_image_api::{Image, Mode, PackedPixels};
use stilra_image_render::render;
use stilra_image_wallpaper::published;

/// A monitor to find a wallpaper for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub connector: String,
    /// Make, model and serial; empty without them.
    pub description: String,
}

/// Readable wallpaper of one account, for each of its monitors.
///
/// ```no_run
/// use std::path::Path;
/// use stilra_lock_screen::wallpaper::Wallpaper;
/// let wallpaper = Wallpaper::load(Some(Path::new("/home/alice")));
/// ```
#[derive(Default)]
pub struct Wallpaper {
    /// Frames the account's session last showed, by output name, already placed and composed.
    published: Vec<(String, Still)>,
    /// What the configuration names, each different setting once.
    configured: Vec<Picture>,
    /// Where the one for every monitor is, when it could be read.
    shared: Option<usize>,
    /// Where those of single monitors are, by connector.
    own: Vec<(String, usize)>,
}

enum Picture {
    /// Placed with the configured mode over the color.
    Placed(Still, Mode, u32),
    Solid(u32),
}

impl Picture {
    fn backdrop(&mut self, size: (usize, usize)) -> Option<Cow<'_, Image>> {
        match self {
            Self::Placed(still, mode, color) => {
                if *mode == Mode::Fill && still.opaque {
                    return Some(Cow::Borrowed(still.raster()));
                }

                let pixels = render(Some(still.raster()), size.0, size.1, *mode, *color)
                    .inspect_err(|error| stilra_app::log("wallpaper composition", error))
                    .ok()?;

                Some(Cow::Owned(Image {
                    width: size.0,
                    height: size.1,
                    pixels,
                }))
            }
            Self::Solid(color) => Some(Cow::Owned(Image {
                width: 1,
                height: 1,
                pixels: vec![*color | 0xff00_0000],
            })),
        }
    }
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
        let mut wallpaper = Self::default();
        config::load(&mut wallpaper, home, None, &[]);
        wallpaper.found()
    }

    /// [`Self::load_for_monitors`] with the setting that is for every monitor.
    pub fn load_for_account(home: Option<&Path>, uid: u32) -> Option<Self> {
        Self::load_for_monitors(home, uid, &[])
    }

    /// Load for the greeter, which runs as another user before sign-in. A frame the account's
    /// session published for a monitor wins over the configured picture. Of that only regular
    /// files owned by `uid` and inside its home are read, links are not followed out of it, and
    /// the source is limited to 16 megapixels.
    pub fn load_for_monitors(home: Option<&Path>, uid: u32, monitors: &[Monitor]) -> Option<Self> {
        Self::find(published::directory().as_deref(), home, uid, monitors)
    }

    fn find(
        store: Option<&Path>,
        home: Option<&Path>,
        uid: u32,
        monitors: &[Monitor],
    ) -> Option<Self> {
        let mut wallpaper = store
            .and_then(|store| Self::load_published(store, uid))
            .unwrap_or_default();
        let missing: Vec<_> = monitors
            .iter()
            .filter(|monitor| {
                let names = published::lookup_names(&monitor.connector, &monitor.description);
                !wallpaper.is_published_for(&names)
            })
            .cloned()
            .collect();

        if (wallpaper.published.is_empty() || !missing.is_empty())
            && let Some(home) = home
        {
            config::load_confined(&mut wallpaper, home, uid, &missing);
        }

        wallpaper.found()
    }

    /// The frames published for `uid` in the greeter's store, if any.
    pub fn load_published(directory: &Path, uid: u32) -> Option<Self> {
        let published = published::read_account(directory, uid)
            .into_iter()
            .map(|(name, image)| (name, Still::new(image)))
            .collect();

        Self {
            published,
            ..Self::default()
        }
        .found()
    }

    fn found(self) -> Option<Self> {
        (!self.published.is_empty() || !self.configured.is_empty()).then_some(self)
    }

    /// Whether the account's session published a frame.
    pub fn is_published(&self) -> bool {
        !self.published.is_empty()
    }

    /// Whether it published one for the monitor with these names.
    pub fn is_published_for(&self, names: &[String]) -> bool {
        self.published_for(names).is_some()
    }

    fn published_for(&self, names: &[String]) -> Option<usize> {
        // perf-ok: three names, at most eight frames
        names
            .iter()
            .find_map(|wanted| self.published.iter().position(|(name, _)| name == wanted))
    }

    /// Compact the sources after the outputs have built their backdrops.
    pub fn compact(&mut self) {
        let configured = self
            .configured
            .iter_mut()
            .filter_map(|picture| match picture {
                Picture::Placed(still, ..) => Some(still),
                Picture::Solid(_) => None,
            });

        self.published
            .iter_mut()
            .map(|(_, still)| still)
            .chain(configured)
            .for_each(Still::compact);
    }

    /// The unblurred backdrop for one output of `size` physical pixels, placed as the desktop
    /// places it: the frame published under the first of `names` that has one, else the picture
    /// configured for that monitor or for every one. Without any of them, a frame published for
    /// another monitor, one of the same size first. `names` ends with the connector.
    pub fn backdrop(&mut self, names: &[String], size: (usize, usize)) -> Option<Cow<'_, Image>> {
        let own = self
            .own
            .iter()
            .find(|(connector, _)| Some(connector) == names.last())
            .map(|&(_, index)| index);

        if let Some(frame) = self.published_for(names) {
            return Some(Cow::Borrowed(self.published[frame].1.raster()));
        }

        if let Some(index) = own.or(self.shared) {
            return self.configured[index].backdrop(size);
        }

        let same_size =
            |(_, still): &(String, Still)| (still.image.width, still.image.height) == size;
        let frame = self.published.iter().position(same_size).unwrap_or(0);

        Some(Cow::Borrowed(self.published.get_mut(frame)?.1.raster()))
    }
}

/// Follows links like the account itself would. A pipe or device is rejected without blocking.
pub(super) fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    config::read_file(stilra_sys::fs::open_regular_follow_links(path).ok()?, limit)
}

#[cfg(test)]
mod tests;

#[test]
fn translucent_fill_matches_published_composition() {
    let image = Image {
        width: 2,
        height: 1,
        pixels: vec![0x00ff0000, 0x80ff0000],
    };
    let expected = render(Some(&image), 2, 1, Mode::Fill, 0x005500).unwrap();
    let mut configured = Picture::Placed(Still::new(image), Mode::Fill, 0x005500);
    let backdrop = configured.backdrop((2, 1)).unwrap();
    assert_eq!(backdrop.pixels, expected);
    assert_eq!(backdrop.pixels[0], 0xff005500);
}

#[test]
fn opaque_fill_borrows_the_restored_raster_without_scaling() {
    let image = Image {
        width: 1,
        height: 1,
        pixels: vec![0xff123456],
    };
    let mut still = Still::new(image);
    still.compact();
    let mut configured = Picture::Placed(still, Mode::Fill, 0);
    let backdrop = configured.backdrop((2, 1)).unwrap();
    assert!(matches!(backdrop, Cow::Borrowed(_)));
    assert_eq!(backdrop.pixels, [0xff123456]);
}
